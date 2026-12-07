// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-423g`** (`D2-278` đề xuất Agent 0, W9b-2) — **rig cấp cap** cho ảnh driver NVMe chạy
//! bằng `run /nvmesrv.elf` (`exec(path)`): chính sách **nền tảng**, **không** phải driver.
//!
//! # Vì sao cần rig này (đo được, không suy đoán)
//!
//! `KT-422c` nạp ELF **từ đĩa** qua `run` = `EXEC_BEGIN/DATA/END` → `Tcb.Exec`. Ảnh được thay
//! **giữ nguyên CSpace của shell**, mà shell là "app thường": `BootCapLayout` ô `35..39` =
//! `0xFFFF` (`proc_pci::build` đo `shell_slots_empty = 4` mỗi lần boot; chương trình
//! `nvmesrv.elf` đo lại từ phía U-mode: cả 5 ô trả `InvalidCapability` **1**). Không có
//! `self_vspace` + `Untyped` RAM + `Frame` ECAM/BAR thì **không** có đường ABI nào để map BAR0
//! hay mint `DmaRegion` — driver phần cứng **không thể** chạy.
//!
//! Vì vậy "0 dòng `v2/kernel/`" đúng cho **logic driver** (0 dòng: toàn bộ driver nằm ở
//! `v2/user/nvmesrv/`); phần **cấp cap** là chính sách nền tảng, và theo đúng kiến trúc của dự
//! án (`proc_netsrv`/`proc_fs_srv`/`proc_pci`) nó là **một tệp kernel có tên**, không phải code
//! trong driver. Tệp này **không** chứa driver, **không** chứa thanh ghi NVMe, **không** đọc/ghi
//! block — chỉ **chuyển** cap mà rig FS đã dựng (cùng nguồn `Untyped`/`Frame`, khác cspace) sang
//! cspace của ảnh vừa `exec`.
//!
//! # Vì sao **copy** cap của rig FS thay vì cấp mới
//!
//! Ảnh `product-all` dùng **6/6** khe `Untyped` (`MAX_UNTYPEDS` là hằng bố cục — **không** nới):
//! `fs_qemu` đã giữ `ram_untyped` 8 MiB + `Frame` 2 MiB của leaf BAR (`proc_fs_srv`). Cấp mới sẽ
//! `NotEnoughMemory`; `CNode.Copy` cho ảnh `nvmesrv` **cùng object**, khác cspace — đúng tiền lệ
//! `KT-421c` (probe dùng lại cap của netsrv) và `KT-422c` (fs dùng lại cap của netsrv).
#![allow(dead_code)]

use core::sync::atomic::{AtomicU32, Ordering};

use crate::proc_abi::ep;
use vifast_core::{CapId, ObjId, ObjType, SlotRef};

/// Ô cap `VSpace` của **chính** ảnh — `BootCapLayout.self_vspace`
/// ([`crate::proc_abi::SELF_VSPACE`]).
pub const SELF_VSPACE: usize = crate::proc_abi::SELF_VSPACE;
/// Ô `Untyped` RAM (`BootCapLayout.ram_untyped`) — nguồn `Untyped.Retype(Frame)` cho DMA.
pub const RAM_UNTYPED_SLOT: usize = crate::proc_abi::RAM_UNTYPED_SLOT;
/// Ô `IrqControl` (`BootCapLayout.irq_ctrl`) — driver poll **không** dùng; giữ đủ bố cục.
pub const IRQ_CTRL_SLOT: usize = crate::proc_abi::IRQ_CTRL_SLOT;
/// Ô `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
pub const PCI_ECAM_SLOT: usize = crate::proc_abi::PCI_ECAM_SLOT;
/// Ô `Frame` 2 MiB leaf BAR (`BootCapLayout.pci_mmio`) — cửa sổ MMIO của ổ NVMe.
pub const PCI_MMIO_SLOT: usize = crate::proc_abi::PCI_MMIO_SLOT;

/// Đường dẫn ảnh **dịch vụ khối NVMe** (`KT-423h`) — được cấp cap hạ tầng qua đường `run`.
/// Mọi ảnh khác (`/hello.elf`, `/u1a.elf`, `/vishell.elf`, …) **không** bị đổi hành vi một byte.
pub const NVME_PATH: &[u8] = b"/nvmesrv.elf";

/// **`KT-423h`** — ảnh **probe** I/O thật của `KT-423g` (write/flush/read/verify) trên đĩa NVMe
/// **chưa format**. Cùng crate, **tách file ELF** để giữ ngân sách text 16 KiB của từng ảnh
/// (`nvmesrv.elf` là dịch vụ). Cùng chính sách cap như [`NVME_PATH`].
pub const NVME_PROBE_PATH: &[u8] = b"/nvme-probe.elf";

/// PA của khung **2 MiB** cấp cho arena DMA của driver — **RAM QEMU thật**, `virt` 128 MiB
/// (`0x8000_0000..0x8800_0000`), nằm **sau** mọi arena đã reserved:
/// netsrv `0x8140_0000+8 MiB`, fs `0x8240_0000+8 MiB`, cửa sổ PA của fs
/// `0x82C0_0000+8 MiB` (kết thúc `0x8340_0000`) ⇒ `0x8340_0000..0x8360_0000` trống, căn 2 MiB.
///
/// Vì sao **không** lấy từ `Untyped`: `Retype(Frame, 2 MiB)` qua ABI trả **`NotEnoughMemory` 9**
/// trên **cả** `Untyped` RAM của rig FS (8 MiB đã dùng hết, đo `run15`) **lẫn** `Untyped` nạp ảnh
/// (đo `run27`); còn `Machine::retype(Frame)` phía kernel trả **`NotSupported` 18** (đo `run25`).
/// `add_boot_frame` là API **duy nhất** dựng `Frame` trên PA thật mà không đốt khe `Untyped` nào —
/// cùng khuôn `proc_fs_srv` dùng cho arena thiết bị (`DEV_PA_BASE`, `D2-275` Q5 #1).
pub const DMA_FRAME_PA: u64 = 0x8340_0000;

/// CNode của rig FS (`proc_fs_srv::build`) — nguồn **copy** cap hạ tầng; `0` = rig FS vắng
/// (boot không có đĩa: `# product fs: no device`).
static FS_CNODE: AtomicU32 = AtomicU32::new(0);

/// Cap `Frame` **2 MiB** cấp **riêng** cho arena DMA của driver (`proc_rt` retype từ `Untyped`
/// nạp ảnh). Vì sao **không** dùng `Untyped` RAM của rig FS: `fs_qemu` sống suốt phiên và đã ăn
/// hết cửa sổ 8 MiB — đo được `Untyped.Retype(Frame, 2 MiB)` ⇒ **`NotEnoughMemory` 9**
/// (`# nvme: found=0 stage=retype_frame err=9`). `0` = chưa có (fail-closed).
static DMA_FRAME: AtomicU32 = AtomicU32::new(0);

/// Cap `Untyped` **nạp ảnh** (`load_untyped`, 24 MiB, mới dùng ~1 MiB) — nguồn cho ô
/// [`RAM_UNTYPED_SLOT`] của ảnh driver: ảnh tự `Retype(Frame, 2 MiB)` **qua ABI** (đường **duy
/// nhất** hỗ trợ `Frame`; `Machine::retype` phía kernel trả `NotSupported` 18 — đo `run25`), còn
/// `Untyped` RAM của rig FS thì đã cạn (`NotEnoughMemory` 9 — đo `run15`).
static LOAD_UNTYPED: AtomicU32 = AtomicU32::new(0);

// ---------------------------------------------------------------------------------------------
// **`KT-423h`** — kênh `blk.vidl` giữa `fssrv` (`fs_qemu`) và `nvmesrv` (`run /nvmesrv.elf`) +
// **một** Frame 4 KiB dùng chung cho dữ liệu sector.
//
// Vì sao kernel: hai tiến trình được nạp ở **hai thời điểm** (`fs_qemu` lúc boot, `nvmesrv` qua
// `exec(path)` sau) và `exec` giữ nguyên cnode gốc ⇒ kernel chỉ cần **cấp cap** (Endpoint + Frame)
// vào đúng ô cố định; **0 dòng driver**, 0 dòng FS. Đây là cùng khuôn `proc_fs_srv`/`proc_netsrv`
// (`D2-278`: rig cấp cap là chính sách nền tảng, driver là U-mode).
//
// Ô được chọn **ngoài** mọi bố cục boot/rig đang dùng (`BootCapLayout` 10/20/28/30..39, ô nháp
// 0/40/41/43/62 của các rig khác): 43 (Frame chia sẻ), 46/47 (Endpoint request/reply `blk.vidl`).
// **`KT-425`** — ô 48 (kênh `ns.vidl` tạm) **không còn** dùng.
// ---------------------------------------------------------------------------------------------

/// Ô cap `Frame` 4 KiB **dùng chung** giữa `fs_qemu` và `nvmesrv` (dữ liệu `blk.vidl`).
pub const SHARED_FRAME_SLOT: usize = 43;
/// PA thật của Frame chia sẻ — sau khung DMA 2 MiB của driver ([`DMA_FRAME_PA`]..
/// `0x8360_0000`), trong RAM QEMU `virt` 128 MiB.
pub const SHARED_FRAME_PA: u64 = 0x8360_0000;
/// Cỡ Frame chia sẻ: **4 KiB** (`add_boot_frame` chỉ nhận `12`/`21`/`30`; một sector 512 B +
/// dư cho PRP/list là đủ, không đốt thêm bộ nhớ).
pub const SHARED_FRAME_BITS: u8 = 12;
/// **`KT-425`** — kênh `ns.vidl` **tạm** (ô 48) của `KT-423h` **đã bỏ**: `nvmesrv` đăng ký `blk`
/// với **`namesrv` thật** trên `NS_EP` (ô 28, `proc_namesrv`), `fssrv` `lookup` cùng endpoint.
/// Không còn endpoint/ô nào riêng cho đăng ký tên trong rig này.

/// Ghi nhớ cnode của rig FS (`proc_rt` gọi ngay sau `proc_fs_srv::build`).
pub fn remember_fs(cnode: ObjId) {
    FS_CNODE.store(cnode, Ordering::Release);
}

/// `proc_rt` ghi nhớ `Frame` 2 MiB **đã** retype từ `Untyped` nạp ảnh (rig **cấp**, driver
/// **dùng** — `D2-278`).
pub fn remember_dma_frame(frame: CapId) {
    DMA_FRAME.store(frame, Ordering::Release);
}

/// `proc_rt` ghi nhớ cap `Untyped` nạp ảnh (nguồn `Retype(Frame)` cho arena DMA của driver).
pub fn remember_load_untyped(cap: CapId) {
    LOAD_UNTYPED.store(cap, Ordering::Release);
}

/// **`KT-423h`** — cấp kênh `blk.vidl` cho cặp `fssrv` (cnode `fs`) ↔ `nvmesrv` (`run`).
///
/// Trả `true` ⇔ đủ **3** cap (2 Endpoint + 1 Frame) đã nằm ở **cả** cnode gốc (ảnh `exec` của
/// shell thấy) **lẫn** cnode rig FS. Không cấp cap nào ngoài `Untyped` lõi đã có (root slot 0 là
/// nguồn duy nhất) ⇒ **không** nới `MAX_UNTYPEDS`/`MAX_MAPPINGS`.
///
/// Fail-closed: bất kỳ bước nào hỏng ⇒ `false`; caller in `# product fs: … blk_ipc=0` và
/// `nvmesrv`/`fssrv` không thấy endpoint (`ns.vidl` ⇒ `SlotEmpty` 8, mount dừng **có tên**).
pub fn publish(m: &mut vifast_plat_riscv64::KernelMachine, root: ObjId, fs: ObjId) -> bool {
    let source = SlotRef::new(root, 0);
    // (1) Hai Endpoint: request/reply `blk.vidl` (`KT-425` bỏ kênh đăng ký tên 48 — `ns.vidl`
    //     đi qua `NS_EP` 28 của namesrv thật).
    for slot in [ep::BLK_REQ, ep::BLK_REPLY] {
        let Ok(cap) = m.retype(source, ObjType::Endpoint, 0, 0) else {
            return false;
        };
        if m.put_cap(root, slot, cap).is_err() {
            return false;
        }
        if m.copy(SlotRef::new(root, slot), SlotRef::new(fs, slot))
            .is_err()
        {
            return false;
        }
    }
    // (2) Một Frame 4 KiB dùng chung cho dữ liệu sector (xem đầu mục).
    let Ok(frame) = m.add_boot_frame(SHARED_FRAME_PA, SHARED_FRAME_BITS) else {
        return false;
    };
    if m.put_cap(root, SHARED_FRAME_SLOT, frame).is_err() {
        return false;
    }
    m.copy(
        SlotRef::new(root, SHARED_FRAME_SLOT),
        SlotRef::new(fs, SHARED_FRAME_SLOT),
    )
    .is_ok()
}

/// `true` ⇔ `path` là **một trong hai** ảnh NVMe U-mode (dịch vụ / probe) — so **từng byte**,
/// không `starts_with` (đường dẫn khác không được cấp cap phần cứng).
pub fn is_nvme_path(path: &[u8]) -> bool {
    (path.len() == NVME_PATH.len() && path == NVME_PATH)
        || (path.len() == NVME_PROBE_PATH.len() && path == NVME_PROBE_PATH)
}

/// Số ô cap hạ tầng đã chuyển được (5 = đủ) — evidence `# nvme: rig caps=N`.
///
/// `root` = cnode gốc (nơi `Tcb.Exec` để cap `VSpace` mới **đã** nằm ở `35`? Không: ảnh `exec`
/// nhận `self_vspace` từ **caller**), `vspace` = CapId `VSpace` **mới** của ảnh vừa `exec`
/// (`LoadedInit.vspace` sau `exec_bytes_with_stack` → `ExecReport.new_vspace`).
pub fn lend(m: &mut vifast_plat_riscv64::KernelMachine, root: ObjId, vspace: CapId) -> u32 {
    let fs = FS_CNODE.load(Ordering::Acquire);
    if fs == 0 {
        return 0;
    }
    let mut moved = 0u32;
    // (1) `VSpace` của **chính** ảnh — cap `root_cap` do loader cấp (chưa nằm trong cnode nào).
    if m.put_cap(root, SELF_VSPACE, vspace).is_ok() {
        moved += 1;
    }
    // (2) `Untyped` RAM: **khung DMA 2 MiB riêng** (rig retype sẵn) thay vì copy `Untyped` của
    //     rig FS — cửa sổ 8 MiB của fs đã cạn (đo `NotEnoughMemory` 9), xem [`DMA_FRAME`].
    // `Untyped` nạp ảnh **trước** (ảnh tự `Retype(Frame, 2 MiB)` qua ABI = đường duy nhất hỗ trợ
    // Frame); rồi tới khung dựng sẵn; cuối cùng là `Untyped` RAM của rig FS (đã cạn).
    // Thứ tự ưu tiên: **khung 2 MiB thật** (`add_boot_frame`) → `Untyped` nạp ảnh → `Untyped` rig FS.
    let untyped = LOAD_UNTYPED.load(Ordering::Acquire);
    let dma = DMA_FRAME.load(Ordering::Acquire);
    let mut placed = false;
    if dma != 0 {
        placed = m.put_cap(root, RAM_UNTYPED_SLOT, dma).is_ok();
    }
    if !placed && untyped != 0 {
        placed = m.put_cap(root, RAM_UNTYPED_SLOT, untyped).is_ok();
    }
    if !placed {
        // Dự phòng: rig chưa cấp được khung 2 MiB riêng ⇒ **copy** `Untyped` RAM của rig FS
        // (cùng object, khác cspace — `KT-421c`); ảnh tự `Retype(Frame)` từ đó.
        placed = m
            .copy(
                SlotRef::new(fs, RAM_UNTYPED_SLOT),
                SlotRef::new(root, RAM_UNTYPED_SLOT),
            )
            .is_ok();
    }
    if placed {
        moved += 1;
    }
    // (3) Ba cap hạ tầng còn lại: **copy** từ cnode rig FS sang cnode gốc (cùng object — `KT-421c`).
    for slot in [IRQ_CTRL_SLOT, PCI_ECAM_SLOT, PCI_MMIO_SLOT] {
        if m.copy(SlotRef::new(fs, slot), SlotRef::new(root, slot))
            .is_ok()
        {
            moved += 1;
        }
    }
    moved
}
