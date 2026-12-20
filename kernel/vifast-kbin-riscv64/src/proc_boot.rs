// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-446`** (`D2-314`, R1) — **phần khởi tạo / dựng rig thiết bị / arena** của runtime shell
//! ảnh sản phẩm, tách khỏi [`crate::proc_rt`] để **cả hai** tệp dưới 900 dòng (trần R1 là
//! 1.500 dòng/tệp). Đây là **chuyển mã**: logic, thứ tự khởi tạo, mọi dòng evidence `# product …`
//! và mọi nhánh lỗi có tên giữ **nguyên văn** bản gốc (KT-77b…KT-443).
//!
//! [`boot`] đi đúng trình tự cũ trong `proc_rt::run`: dựng arena/ring → nạp `procsrv`/`shell` →
//! gán BAR + chạy bounded các server thiết bị U-mode → nạp `netsrv`/`namesrv`/probe PCI/`fs_qemu`
//! → dựng bảng [`crate::proc_rt::Task`] → trả [`Boot`]. Vòng chạy U-mode (`turn`/`service`/
//! `rx_window`/`run`) ở [`crate::proc_rt`].

use core::fmt::Write;

#[cfg(any(
    feature = "product-fs",
    feature = "product-net",
    feature = "product-exec"
))]
use vifast_core::SlotRef;
use vifast_core::{CapId, ObjId};
use vifast_plat_common::PlatformWriter;
#[cfg(any(
    feature = "product-fs",
    feature = "product-net",
    feature = "product-exec"
))]
use vifast_plat_riscv64::core_bridge;
use vifast_plat_riscv64::obj as aobj;
use vifast_plat_riscv64::user;
#[cfg(feature = "product-exec")]
use vifast_plat_riscv64::user::Stop;
use vifast_plat_riscv64::{uart_console, Riscv64Virt};

use crate::proc_abi::ep;
use crate::proc_abi::*;
/// **`KT-422c`** — rig U-mode của driver `virtio-blk` + `vifast-fs` (thay `proc_fs.rs` của
/// `KT-77c`, đã xoá cùng driver S-mode).
#[cfg(feature = "product-fs")]
use crate::proc_fs_srv;
/// **`KT-423j-b`** — rig cap của driver `virtio-gpu` U-mode (`vifast-gpusrv`, `KT-423`).
/// **`KT-435b`** — ảnh gộp `product-gpu-input` dùng **cùng** mô-đun rig (thêm leaf BAR bàn phím).
#[cfg(any(feature = "product-gpu", feature = "product-gpu-input"))]
use crate::proc_gpu;
/// **`KT-423j`** — rig cap của driver `virtio-keyboard` U-mode (`vifast-inputsrv`, `KT-423c`).
/// Ảnh gộp gọi [`crate::proc_gpu::run_product`] (dùng `crate::proc_input::open_bars` trực tiếp).
#[cfg(feature = "product-input")]
use crate::proc_input;
#[cfg(feature = "product-net")]
use crate::proc_netsrv;
#[cfg(feature = "product-exec")]
use crate::proc_pci;
/// **`KT-423j`** — rig cap của driver `virtio-rng` U-mode (`vifast-rngsrv`, `KT-423d`).
#[cfg(feature = "product-rng")]
use crate::proc_rng;
#[cfg(any(
    feature = "product-rng",
    feature = "product-input",
    feature = "product-gpu"
))]
use crate::proc_rt::device_srv_open;
use crate::proc_rt::{
    build_rig, fail, Task, RX_WINDOW_TICKS, T_KERN, T_PROCSRV, T_SHELL, T_VICTIM, WATCHDOG_SECS,
};
// ---------------------------------------------------------------------------------------------
// **`Q-3b`** — ba ô cap **nội bộ ảnh** của shell cho client `socket.vidl` (chỉ ảnh có **cả** FS
// + exec, tức `product-all`/`product-general`, mới nối):
//
// | ô | cap | nguồn |
// |---:|---|---|
// | 45 | `Endpoint` **request** của `netsrv` | `CNode.Copy` từ cnode riêng của netsrv (ô 9) |
// | 48 | `Endpoint` **reply** của `netsrv` | `CNode.Copy` từ cnode riêng của netsrv (ô 15) |
// | 51 | `Frame` 4 KiB **buffer** `socket.vidl` | Frame **IPC buffer** có sẵn của shell |
//
// Ba ô không thuộc bố cục nào (`44` = notification UART General, `46/47` = `blk.vidl` của
// `nvmesrv`, `49/50` = bundle `exec`). Đây là hằng **kernel ↔ `shell.elf`** (U-mode không link
// crate kernel), đúng khuôn `ep::FS` của `KT-422c` — không phải ABI boot.
// ---------------------------------------------------------------------------------------------
/// Ô cap `Endpoint` request của `netsrv` trong cspace gốc (shell `NBSend` tới).
#[allow(dead_code)] // dùng theo tổ hợp feature (product-net/fs/exec)
const NET_EP_SLOT: usize = 45;
/// Ô cap `Endpoint` reply của `netsrv` trong cspace gốc (shell `NBRecv` kết quả).
#[allow(dead_code)] // dùng theo tổ hợp feature (product-net/fs/exec)
const NET_REPLY_SLOT: usize = 48;
/// Ô cap `Frame` buffer dữ liệu của `socket.vidl send/recv` (trang IPC buffer của shell).
#[allow(dead_code)] // dùng theo tổ hợp feature (product-net/fs/exec)
const SHELL_BUF_SLOT: usize = 51;
// **`KT-474`** — `run_device_srv` chỉ còn dùng cho ảnh rng/gpu (ảnh `product-input` chuyển sang
// `proc_irq::run_device_srv_irq`); gọi qua đường đầy đủ để ảnh một-thiết-bị không `unused`.
// **Sửa hồi quy T2 (2026-12-09 01:30)**: hàm trong `proc_rt` có `#[cfg(any(product-rng,
// product-input, product-gpu, product-gpu-input))]` ⇒ import trần làm ảnh `product-all`
// (không bật các feature đó) lỗi `E0432 unresolved import`. Gate import **đúng** cùng điều kiện.
// **`KT-685`** — import chỉ cần cho **rng**/**gpu**: ảnh `product-input` chuyển sang
// `proc_irq::run_device_srv_irq`, ảnh `product-gpu-input` gọi `run_device_srv` từ `proc_gpu.rs`
// (không qua tệp này) ⇒ hai biến thể đó bị clippy `-D warnings` báo `unused import`.
#[cfg(any(feature = "product-rng", feature = "product-gpu"))]
use crate::proc_rt::run_device_srv;
#[cfg(feature = "product-exec")]
use crate::proc_rt::{stop_code, stop_name, turn};

// ---------------------------------------------------------------------------------------------
// Hằng/static **chỉ dùng lúc khởi tạo** (chuyển nguyên văn từ `proc_rt.rs`)
// ---------------------------------------------------------------------------------------------

/// **`KT-420e`** — ô chương trình U-mode của probe PCI (`user::MAX_PROCS = 6`: ô 0 `procsrv`,
/// 1 `shell`, 2 `netsrv`, **3** probe, **4** `fs_qemu`).
#[cfg(feature = "product-exec")]
const SLOT_PCI: usize = 3;

// **`KT-439`** — ô `SLOT_FS` + `FS_QEMU_ELF` chuyển sang `proc_fs_srv` cùng khối nạp (trần R1
// `1500` dòng của tệp này, `D2-301`).

/// **`KT-423j`** — ô chương trình U-mode của `rng_qemu`. **Dùng lại ô 2** (`netsrv`) thay vì mở
/// ô mới: `vifast_plat_riscv64::user::MAX_PROCS` là **6** và `product-all` đã dùng `0..4`; ảnh
/// `product-rng` (chỉ `product-shell`) không có netsrv nên ô 2 trống, và `#[cfg]` dưới đây khoá
/// hai feature lại với nhau để không bao giờ hai tiến trình tranh một ô bảng dải.
#[cfg(feature = "product-rng")]
const SLOT_RNG: usize = 2;

/// Số lượt U-mode tối đa của `rng_qemu` (32 mẫu entropy 64 B + bring-up); chặn trên fail-closed,
/// không phải ngưỡng thời gian.
#[cfg(feature = "product-rng")]
const RNG_BOOT_TURNS: usize = 64;

/// **`KT-423j`** — ô chương trình U-mode của `input_qemu` (dùng lại ô 2 như `rng_qemu`: mỗi ảnh
/// chỉ bật **một** server thiết bị, và `MAX_PROCS` của loader là **6** — không mở ô mới).
#[cfg(feature = "product-input")]
const SLOT_INPUT: usize = 2;

/// Số lượt U-mode tối đa của `input_qemu` (8 lượt poll × `Yield` + bring-up); chặn trên
/// fail-closed, **không** phải ngưỡng thời gian.
#[cfg(feature = "product-input")]
const INPUT_BOOT_TURNS: usize = 24;

/// **`KT-423j-b`** — ô chương trình U-mode của `gpu_qemu` (dùng lại ô 2 như `rng_qemu`/
/// `input_qemu`: mỗi ảnh chỉ bật **một** server thiết bị, `MAX_PROCS` của loader là **6**).
#[cfg(feature = "product-gpu")]
const SLOT_GPU: usize = 2;

/// Số lượt U-mode tối đa của `gpu_qemu` (init + 6 lệnh 2D + tô framebuffer + flush); chặn trên
/// fail-closed, **không** phải ngưỡng thời gian.
#[cfg(feature = "product-gpu")]
const GPU_BOOT_TURNS: usize = 32;

/// **`KT-422c`** — `fs_qemu` **bật** (`true`): `Fs` nay ở `.bss` (`StaticSlot` + `initialize()`)
/// nên stack 3 trang là đủ (bản cũ cần ~50 KiB cho `mount` và đã tạm chặn); driver chạy **thật**
/// (`# blk:` tới `q=8 flush=1` trước khi mount).
#[cfg(feature = "product-fs")]
const FS_SRV_ENABLED: bool = true;

/// Số lượt U-mode tối đa của probe trước khi coi là treo (probe chỉ in 1–2 dòng rồi `Exit`;
/// 8 lượt là **chặn trên** fail-closed, không phải ngưỡng thời gian).
#[cfg(feature = "product-exec")]
const PCI_PROBE_TURNS: usize = 8;
/// ELF U-mode do `build.rs` sinh (cùng nguồn với ảnh test: `init/procsrv_user.rs`,
/// `init/shell_user.rs`); `CARGO_FEATURE_USER` bật ⇒ `build.rs` đã sinh hai tệp này.
static PROCSRV_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/procsrv.elf"));
static SHELL_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/shell.elf"));
/// **`KT-423j`** — entropy server U-mode của ảnh sản phẩm (`product-rng`): **driver
/// `virtio-rng` thật** + cổng chất lượng `rngdev` (crate `vifast-rngsrv`,
/// `forbid(unsafe_code)`). Cnode riêng do [`proc_rng::build`] dựng.
#[cfg(feature = "product-rng")]
static RNG_QEMU_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rng_qemu.elf"));
/// **`KT-423j`** — bàn phím server U-mode của ảnh sản phẩm (`product-input`): **driver
/// `virtio-keyboard` thật** (hai virtqueue) + giải mã `EV_KEY` → ASCII (crate `vifast-inputsrv`,
/// `forbid(unsafe_code)`). Cnode riêng do [`proc_input::build`] dựng.
#[cfg(feature = "product-input")]
static INPUT_QEMU_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/input_qemu.elf"));
/// **`KT-423j-b`** — GPU server U-mode của ảnh sản phẩm (`product-gpu`): **driver `virtio-gpu`
/// 2D thật** + tô 4 vùng màu + `sha` (crate `vifast-gpusrv`, `forbid(unsafe_code)`). Cnode riêng
/// do [`proc_gpu::build`] dựng.
#[cfg(feature = "product-gpu")]
static GPU_QEMU_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/gpu_qemu.elf"));

/// **`KT-420e`** (`D2-274` §2) — probe PCI U-mode của ảnh sản phẩm (`product-exec`): tự map ECAM
/// từ cap boot 2 MiB, quét config space, `Frame.GetAddress` ra PA. **Một** `pv_need` của
/// `v2/test/boot/product-riscv64.sh` canh dòng `# pci:` của nó — **0 ảnh ktest mới**.
#[cfg(feature = "product-exec")]
static PCI_PROBE_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pci_probe.elf"));

/// Vùng RAM cho Untyped **U2** của pha shell (VSpace/Frame/ring) — ngoài mọi vùng kernel/object
/// layer; PA thật, **không** đụng trần `.data+.bss` (D2-72 Q5). Cùng dải với ảnh test để hai ảnh
/// không lệch bản đồ bộ nhớ.
const PROD_ARENA_BASE: u64 = 0x8100_0000;
const PROD_ARENA_BYTES: u32 = 512 * 1024;
const PROD_PA_BASE: u64 = 0x8120_0000;

/// **D2-102a** — kiểu đầu vào của shell, in kèm nhãn `const:` trong dòng evidence (giá trị cấu
/// hình, không phải số đo): byte đi từ **ngoài** qua UART, kernel không cắm script.
const INPUT_MODE: &str = "serial";
/// Số lần kernel tự bơm payload vào ring (ảnh sản phẩm: không lần nào).
const INJECT_COUNT: u8 = 0;
/// Đường byte của ảnh sản phẩm: ngắt RX của UART → PLIC → ring → U-mode.
const RX_PATH: &str = "uart-rx-irq->plic->ring->u-mode";

/// Toàn bộ trạng thái **khởi tạo xong** mà vòng chạy U-mode cần — đúng các biến cục bộ của
/// `proc_rt::run` trước `KT-446`, chỉ gom vào **một** giá trị trả về (không đổi thứ tự khởi tạo).
///
/// **`KT-892`** (`DM-21b`) — không còn trả `Boot` theo giá trị: `Boot` nằm trong static
/// [`BOOT`] (`Scratch<Boot>`, tầng kbin, 0 unsafe mới), [`boot`] ghi **tại chỗ** và
/// `proc_rt::run` mượn `&mut Boot` (destructure tham chiếu — 0 copy `Task`/`Namesrv`).
/// `net_task`/`fs_task` là `Task` + cờ `*_present` (không `Option<Task>`/`Task::new` tạm).
pub(crate) struct Boot {
    /// Cspace/TCB của procsrv/shell ([`crate::proc_rt::Rig`]).
    pub(crate) rig: crate::proc_rt::Rig,
    /// Hai tác vụ sống của vòng chính: `procsrv` ([`T_PROCSRV`]) + `shell` ([`T_SHELL`]).
    pub(crate) tasks: [Task; 2],
    #[cfg(feature = "product-net")]
    pub(crate) net_task: Task,
    #[cfg(feature = "product-net")]
    pub(crate) net_present: bool,
    #[cfg(feature = "product-net")]
    pub(crate) net_rig: Option<proc_netsrv::NetRig>,
    #[cfg(feature = "product-net")]
    pub(crate) net_exit: Option<u64>,
    #[cfg(feature = "product-net")]
    pub(crate) net_device: bool,
    #[cfg(feature = "product-fs")]
    pub(crate) fs_task: Task,
    #[cfg(feature = "product-fs")]
    pub(crate) fs_present: bool,
    #[cfg(feature = "product-fs")]
    pub(crate) fs_tcb: Option<ObjId>,
    #[cfg(feature = "product-fs")]
    pub(crate) fs_exit: Option<u64>,
    #[cfg(feature = "product-fs")]
    pub(crate) fs_ram_cap: Option<CapId>,
    #[cfg(feature = "product-fs")]
    pub(crate) fs_cnode: Option<ObjId>,
    #[cfg(feature = "product-fs")]
    pub(crate) ns: crate::proc_namesrv::Namesrv,
    #[cfg(feature = "product-fs")]
    pub(crate) fs_device: bool,
    /// **`KT-680`** — cap nạp con cho `product-exec` (rig exec đọc qua `proc_rt::run`).
    #[cfg(feature = "product-exec")]
    pub(crate) exec_untyped: CapId,
}

impl Boot {
    /// **`KT-892`** (`DM-21b`) — trạng thái rỗng **const** cho `static BOOT`; mọi trường 0 ⇒
    /// `.bss` (trừ `Rig`/`Task`/`Namesrv` đều toàn 0). [`boot`] ghi đè từng trường tại chỗ.
    pub(crate) const fn empty() -> Self {
        Self {
            rig: crate::proc_rt::Rig::empty(),
            tasks: [Task::empty(0), Task::empty(1)],
            #[cfg(feature = "product-net")]
            net_task: Task::empty(0),
            #[cfg(feature = "product-net")]
            net_present: false,
            #[cfg(feature = "product-net")]
            net_rig: None,
            #[cfg(feature = "product-net")]
            net_exit: None,
            #[cfg(feature = "product-net")]
            net_device: false,
            #[cfg(feature = "product-fs")]
            fs_task: Task::empty(0),
            #[cfg(feature = "product-fs")]
            fs_present: false,
            #[cfg(feature = "product-fs")]
            fs_tcb: None,
            #[cfg(feature = "product-fs")]
            fs_exit: None,
            #[cfg(feature = "product-fs")]
            fs_ram_cap: None,
            #[cfg(feature = "product-fs")]
            fs_cnode: None,
            #[cfg(feature = "product-fs")]
            ns: crate::proc_namesrv::Namesrv::new(),
            #[cfg(feature = "product-fs")]
            fs_device: false,
            #[cfg(feature = "product-exec")]
            exec_untyped: 0,
        }
    }
}

/// **`KT-892`** (`DM-21b`) — `Boot` **static** của runtime sản phẩm: `proc_boot::boot` ghi tại
/// chỗ, `proc_rt::run` mượn `&mut` suốt vòng chạy. Bất biến `Scratch`: một người dùng tuần tự
/// trên BSP (giả định D2-84 của `Machine`); không có `BOOT.borrow_mut()` thứ hai/nested.
pub(crate) static BOOT: vifast_plat_riscv64::static_slot::Scratch<Boot> =
    vifast_plat_riscv64::static_slot::Scratch::new(Boot::empty());

/// **`KT-892`** (`DM-21b`) — ô `LoadedInit` **dùng chung tuần tự** cho mọi lần nạp ảnh của
/// boot (`procsrv`/`shell`/`pci probe`/`netsrv`/`fs_qemu`/`namesrv`/`termsrv`/`fsbridge`):
/// loader `_into` ghi **tại chỗ** rồi caller `adopt_loaded` vào `Task` đích. Không còn
/// `LoadedInit`/`InitPages` 1.256/2.024 B trên stack của `proc_boot::boot`/`proc_namesrv::load`.
/// `proc_rt::run` giữ borrow này cho `namesrv::after_exec` (nạp trễ sau `exec`).
pub(crate) static BOOT_LOAD: vifast_plat_riscv64::static_slot::Scratch<user::LoadedInit> =
    vifast_plat_riscv64::static_slot::Scratch::new(user::LoadedInit::empty());

/// **`KT-892`** (`DM-21b`) — `Task` của **probe PCI** (một lượt bounded, `release()` sau khi
/// chạy) nằm static thay vì local 1.560/2.328 B trong `proc_boot::boot` (inline).
#[cfg(feature = "product-exec")]
static PROBE_TASK: vifast_plat_riscv64::static_slot::Scratch<Task> =
    vifast_plat_riscv64::static_slot::Scratch::new(Task::empty(0));

/// Khởi tạo runtime shell sản phẩm — **nguyên văn** đoạn đầu `proc_rt::run` trước `KT-446`
/// (`KT-77b`/`KT-421c`/`KT-422c`/`KT-423g`/`KT-423j`/`KT-436b`/`KT-439`), chỉ đổi chỗ đặt.
pub(crate) fn boot(
    platform: &Riscv64Virt,
    load_untyped: CapId,
    core_untyped: ObjId,
    boot: &mut Boot,
    scratch: &mut user::LoadedInit,
) {
    if !user::init_syscall_stacks() {
        fail(platform, "khong cap duoc stack syscall per-hart");
    }
    let u2 = match aobj::layer().add_untyped(PROD_ARENA_BASE, PROD_ARENA_BYTES, PROD_PA_BASE) {
        Ok(cap) => cap,
        Err(_) => fail(platform, "add_untyped U2"),
    };
    let ring = match uart_console::init_ring(u2) {
        Ok(report) => report,
        Err(stage) => fail(platform, stage),
    };
    // **`KT-429`** — stack `procsrv` **3 trang (12 KiB)**: nó chỉ giữ bảng tiến trình + một lượt
    // IPC `wait`/`kill`; 8 trang chiếm 5 ô `MAX_MAPPINGS` sống cả phiên (trần 64 là hằng cứng).
    // **`KT-436b`** — **1 trang (4 KiB)**: `namesrv` nạp **sớm** giữ thêm 5 ô mapping (`KT-440`
    // đo lại) nên đỉnh `exec` phải vừa 64 (`# product exec: err=3` khi `procsrv` còn 3 trang).
    // `procsrv` chỉ giữ bảng tiến trình **ở static** + một lượt IPC, mọi bộ đệm ≤ 20 B;
    // `KT-440` đã đòi lại ngân sách mapping mà **không** nới hằng nào.
    // **`KT-892`** (`DM-21b`) — loader ghi **tại chỗ** vào `scratch` (`BOOT_LOAD`); `Task` nhận
    // ảnh bằng `reset` → `adopt_loaded` (không `LoadedInit`/`Task` tạm trên stack).
    if let Err(e) =
        user::load_init_slot_with_stack_into(PROCSRV_ELF, load_untyped, SLOT_PROCSRV, 1, scratch)
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product load: procsrv that bai kind={} ({:?})",
            e.name(),
            e
        );
        fail(platform, "load procsrv");
    }
    boot.tasks[0].reset(SLOT_PROCSRV);
    boot.tasks[0].adopt_loaded(scratch);
    // **`KT-422c`/`KT-423g`/`KT-425`** — shell **2 trang**: nhường slot mapping (trần
    // `MAX_MAPPINGS = 64`) cho `exec` con + namesrv; shell chỉ chạy **trước** `exec`. Không nới
    // hằng nào (`KT-423g` đo `# product exec: err=3` khi shell còn 5 trang).
    if let Err(e) =
        user::load_init_slot_with_stack_into(SHELL_ELF, load_untyped, SLOT_SHELL, 2, scratch)
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product load: shell that bai kind={} ({:?})",
            e.name(),
            e
        );
        fail(platform, "load shell");
    }
    boot.tasks[1].reset(SLOT_SHELL);
    boot.tasks[1].adopt_loaded(scratch);
    let (load_ok, ring_mapped) = {
        let procsrv = &boot.tasks[0].loaded;
        let shell = &boot.tasks[1].loaded;
        let load_ok = procsrv.check_ok
            && procsrv.wx_pages == 0
            && procsrv.flags_ok
            && procsrv.high_half_unmapped
            && shell.check_ok
            && shell.wx_pages == 0
            && shell.flags_ok
            && shell.high_half_unmapped;
        let ring_mapped = uart_console::attach(shell.vspace);
        {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product load: procsrv=[0x{:x},0x{:x}) asid={} segs={} stack={} ok={} shell=[0x{:x},0x{:x}) asid={} segs={} stack={} ok={} wx={} high_unmapped={}",
                procsrv.entry,
                procsrv.image_end,
                procsrv.asid,
                procsrv.segments,
                procsrv.stack_pages,
                procsrv.check_ok as u8,
                shell.entry,
                shell.image_end,
                shell.asid,
                shell.segments,
                shell.stack_pages,
                shell.check_ok as u8,
                shell.wx_pages,
                shell.high_half_unmapped as u8,
            );
            let _ = writeln!(
                w,
                "# product ring: pa=0x{:x} va=0x{:x} slots={} slot_bytes={} check={} mapped_shell={}",
                ring.pa, ring.va, ring.slots, ring.slot_bytes, ring.check as u8, ring_mapped as u8
            );
        }
        (load_ok, ring_mapped)
    };
    if !load_ok || !ring.check || !ring_mapped {
        fail(platform, "ke hoach nap shell sai (W^X/cờ/ring)");
    }
    // **`KT-421c`** — phần mạng **duy nhất** còn ở kernel: **gán BAR** cho `virtio-net` (QEMU
    // `virt` không có firmware nào gán — chính sách **nền tảng**, không phải driver). Driver +
    // ngăn xếp + `socket.vidl` chạy ở `netsrv` U-mode; kernel chỉ cấp cap boot (`proc_netsrv::build`).
    // **KT-342a (D2-249)** — **không có NIC** ⇒ chạy tiếp **không mạng**; có thiết bị mà gán BAR
    // hỏng ⇒ PANIC có tên (fail-closed).
    #[cfg(feature = "product-net")]
    let net_device = match proc_netsrv::open() {
        Ok(()) => true,
        Err(proc_netsrv::NetOpenError::NoDevice) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(w, "# product net: no device (chạy tiếp không mạng)");
            false
        }
        Err(why) => fail(platform, why.reason()),
    };

    // **`KT-892`** (`DM-21b`) — rig ghi thẳng vào `Boot` static; `rig` dưới đây là tham chiếu
    // `&mut boot.rig` (các trường khác của `boot` vẫn dùng được — split borrow theo field).
    boot.rig = build_rig(core_untyped);
    let rig = &mut boot.rig;
    // **`Q-3b`** — **nguồn `Frame` cho `buf`** của `socket.vidl send/recv`: `socket.vidl` khai
    // `cap buf frame`, nên client phải có **một** cap `Frame` thật để bàn giao. Nguồn lấy từ
    // **trang IPC buffer có sẵn** của shell (loader đã `Retype(Frame,12)` + map tại
    // `USER_IPC_BUFFER_VA = 0x4002_0000`, `shell.pages`), **không** đốt thêm `Untyped`/khe
    // mapping. Payload nằm ở offset **128** của trang: `0..88` là header IPC (`send_caps` 48..80),
    // `560..` là extra caps — 128..192 trống. Cap đặt ô [`SHELL_BUF_SLOT`] (51); PA in ra để
    // bằng chứng truy vết được (không suy đoán).
    #[cfg(all(feature = "product-fs", feature = "product-exec"))]
    let shell_buf_pa = {
        let ipc_va = vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA;
        let mut index = 0usize;
        let mut frame = None;
        let shell = &boot.tasks[1].loaded;
        while index < shell.pages.len() {
            if shell.pages.va(index) == ipc_va {
                frame = Some(shell.pages.cap(index));
            }
            index += 1;
        }
        let Some(frame) = frame else {
            fail(platform, "net: shell khong co trang IPC buffer");
        };
        let pa = core_bridge::with_machine(|m| m.frame_pa(frame)).unwrap_or(0);
        if core_bridge::with_machine(|m| m.put_cap(rig.root, SHELL_BUF_SLOT, frame)).is_err() {
            fail(platform, "net: cap Frame buffer shell (o 51)");
        }
        pa
    };
    // **`KT-423g`** (`D2-278`) — khung DMA **2 MiB** cho driver NVMe + nhớ cap `Untyped` **nạp
    // ảnh** (24 MiB, mới dùng ~1 MiB) để rig cấp cho ảnh driver ở ô 36 (`Retype(Frame, 2 MiB)`
    // **qua ABI** — `Machine::retype` nội bộ trả `NotSupported` 18; `Untyped` RAM của rig FS đã
    // cạn: `NotEnoughMemory` 9). `put_cap` ô 62 (ngoài `BootCapLayout` ⇒ 0 quyền thêm); không nới
    // khe `Untyped` nào.
    #[cfg(any(feature = "product-fs", feature = "product-exec"))]
    {
        crate::proc_nvme::remember_load_untyped(load_untyped);
        // Khung **2 MiB** trên **RAM thật** (`add_boot_frame` — không đốt khe `Untyped` nào);
        // PA đã reserved trong `proc_nvme::DMA_FRAME_PA`.
        if let Ok(frame) =
            core_bridge::with_machine(|m| m.add_boot_frame(crate::proc_nvme::DMA_FRAME_PA, 21))
        {
            crate::proc_nvme::remember_dma_frame(frame);
        }
    }
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product shell: harts={} procsrv=0x{:x} shell=0x{:x} victim=0x{:x} kern=0x{:x} const:ep_proc={} const:ep_ps={} const:ep_events={} const:slot_cspace={} const:input_mode={} const:inject={}",
            vifast_plat_riscv64::smp::hart_count(),
            rig.tcb_obj[T_PROCSRV],
            rig.tcb_obj[T_SHELL],
            rig.tcb_obj[T_VICTIM],
            rig.tcb_obj[T_KERN],
            ep::PROC,
            ep::PS,
            ep::EVENTS,
            SLOT_CSPACE,
            INPUT_MODE,
            INJECT_COUNT
        );
        let _ = writeln!(
            w,
            "# product rx: const:window_ticks={} const:watchdog_s={} const:rx_path={}",
            RX_WINDOW_TICKS, WATCHDOG_SECS, RX_PATH
        );
    }
    // **`KT-423j`** — server thiết bị **U-mode**: kernel chỉ **gán BAR** (`proc_<kind>::open`) +
    // cấp **năm** cap boot (`proc_<kind>::build`); driver/virtqueue/evidence chạy trong U-mode,
    // runner `v2/test/boot/{rng,input}.sh` chấm dòng `# rng:`/`# input:`. Không có thiết bị ⇒
    // `# product <kind>: no device` + boot tiếp (`KT-342a`); gán BAR hỏng ⇒ `fail` có tên.
    #[cfg(feature = "product-rng")]
    let rng_present = device_srv_open(
        platform,
        proc_rng::open().map_err(|e| match e {
            proc_rng::RngOpenError::NoDevice => None,
            other => Some(other.reason()),
        }),
        "rng",
    );
    #[cfg(feature = "product-rng")]
    if rng_present {
        run_device_srv(
            platform,
            rig.root,
            "rng",
            SLOT_RNG,
            RNG_BOOT_TURNS,
            proc_rng::dev_pa_base(),
            proc_rng::RAM_ARENA_BYTES,
            RNG_QEMU_ELF,
            |m| proc_rng::arena(m).map_err(|e| e.reason()),
            |m, root, us, vspace, ram| proc_rng::build(m, root, us, vspace, ram).tcb_obj,
        );
    }
    #[cfg(feature = "product-input")]
    let input_present = device_srv_open(
        platform,
        proc_input::open().map_err(|e| match e {
            proc_input::InputOpenError::NoDevice => None,
            other => Some(other.reason()),
        }),
        "input",
    );
    #[cfg(feature = "product-input")]
    if input_present {
        // **`KT-474`** (`D2-321` Tường #4) — runner **chờ ngắt thật**: driver `input_qemu` nhận
        // PCI INTx của `virtio-keyboard` qua `IrqHandler.SetNotification` → `Notification`, kernel
        // chỉ giữ **cửa sổ ngắt** S-mode trong lúc driver chặn (tệp mới, 0 % chồng `proc_rt.rs`).
        crate::proc_irq::run_device_srv_irq(
            platform,
            rig.root,
            "input",
            SLOT_INPUT,
            INPUT_BOOT_TURNS,
            proc_input::dev_pa_base(),
            proc_input::RAM_ARENA_BYTES,
            INPUT_QEMU_ELF,
            |m| proc_input::arena(m).map_err(|e| e.reason()),
            |m, root, us, vspace, ram| proc_input::build(m, root, us, vspace, ram).tcb_obj,
        );
    }
    #[cfg(feature = "product-gpu")]
    let gpu_present = device_srv_open(
        platform,
        proc_gpu::open().map_err(|e| match e {
            proc_gpu::GpuOpenError::NoDevice => None,
            other => Some(other.reason()),
        }),
        "gpu",
    );
    #[cfg(feature = "product-gpu")]
    if gpu_present {
        run_device_srv(
            platform,
            rig.root,
            "gpu",
            SLOT_GPU,
            GPU_BOOT_TURNS,
            proc_gpu::dev_pa_base(),
            proc_gpu::RAM_ARENA_BYTES,
            GPU_QEMU_ELF,
            |m| proc_gpu::arena(m).map_err(|e| e.reason()),
            |m, root, us, vspace, ram| proc_gpu::build(m, root, us, vspace, ram).tcb_obj,
        );
    }
    // **`KT-435b`** — **một** tiến trình U-mode mở **cả** hai thiết bị; chi tiết rig/cấp cap và
    // hai lần `device_srv_open` nằm ở [`proc_gpu::run_product`] (giữ `proc_rt` dưới trần R1).
    #[cfg(feature = "product-gpu-input")]
    proc_gpu::run_product(platform, rig.root);
    // **`KT-422c`** — phần **duy nhất** còn ở kernel cho đĩa/FS: **gán BAR** cho `virtio-blk`
    // (firmware-less `rv`: chính sách **nền tảng**, không phải driver). Driver + `vifast-fs` +
    // giao thức FS chạy hoàn toàn ở `fs_qemu` U-mode; kernel chỉ cấp cap (`proc_fs_srv`) và
    // chuyển lượt. **Không có đĩa** ⇒ chạy tiếp không FS (`KT-342a`), không PANIC.
    #[cfg(feature = "product-fs")]
    let fs_device = FS_SRV_ENABLED
        && match proc_fs_srv::open() {
            Ok(()) => true,
            Err(proc_fs_srv::FsOpenError::NoDevice) => {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(w, "# product fs: no device (chay tiep khong FS)");
                false
            }
            Err(why) => fail(platform, why.reason()),
        };
    // **`KT-456`** (`D2-321` Đợt 3a) — **khởi tạo virtio-iommu** **sau** khi xong mọi `pci::init_for` (BAR): driver
    // `fs_qemu` U-mode sẽ tự `Retype(IOSpace)` → `IOSpace.Attach(bdf blk)` → `Frame.MapIo(iova ≠
    // pa)` (năm pha của `plat-riscv64::iommu_user`), nên bảng IOVA của thiết bị phải sẵn sàng
    // **trước** lượt U-mode đầu tiên. Vắng `-device virtio-iommu-pci` là **đường bình thường**:
    // in `ok=0` rồi chạy tiếp, driver giữ `IOVA = PA` (0 hành vi đổi so với trước `KT-456`).
    #[cfg(feature = "iommu")]
    {
        let mut w = PlatformWriter(platform);
        match vifast_plat_riscv64::iommu::init() {
            Ok(report) => {
                let _ = writeln!(
                    w,
                    "# product iommu: bdf=0x{:x} bar=0x{:x} device=0x{:x} granule=0x{:x} status=0x{:x} ok=1",
                    report.iommu_bdf,
                    report.iommu_bar,
                    report.iommu_device,
                    report.page_size_mask,
                    report.status
                );
            }
            Err(error) => {
                let _ = writeln!(
                    w,
                    "# product iommu: no device err={} ok=0 (DMA khong duoc bao ve, IOVA = PA)",
                    error.name()
                );
            }
        }
    }

    // **`KT-421c`** — nguồn nhớ **riêng** của netsrv: `Untyped` RAM 8 MiB căn 2 MiB (ảnh ~76 KiB
    // + stack 32 KiB **không vừa** arena `U0` 96 KiB dùng chung: `Obj(NotEnoughMemory)`), đặt cap
    // vào ô 36 — cùng một Untyped, không đốt thêm khe. **`KT-436b`** — dựng **trước** khối
    // namesrv: namesrv nạp sớm từ **cùng** arena này (nên chỉ 6/6 khe `Untyped` vẫn giữ).
    #[cfg(feature = "product-net")]
    let net_ram_early: Option<vifast_core::CapId> = if net_device {
        match core_bridge::with_machine(proc_netsrv::arena) {
            Ok(cap) => Some(cap),
            Err(why) => fail(platform, why.reason()),
        }
    } else {
        None
    };
    #[cfg(not(feature = "product-net"))]
    let net_ram_early: Option<vifast_core::CapId> = None;
    let _ = net_ram_early;

    // **`KT-436b`** — `namesrv` **thứ tự mới**: `NS_EP`+`Reply` dựng **ngay tại đây** (trước
    // `proc_netsrv::build`) rồi nạp ELF **trước** netsrv. Vì sao buộc phải "sớm" trên ảnh có NIC:
    // netsrv `Call(NS_EP)` trong **khối nạp** của nó, còn netsrv **không thể sống** tới lúc nạp
    // trễ sau `exec` — nó `Exit` ngay sau bring-up. Đường trễ cũng không đủ ngân sách: sau
    // `exec` đã có shell + `fs_qemu` (27 trang) + namesrv (5) + netsrv (30) > 64. Vì vậy đăng ký
    // xong ⇒ netsrv `Exit` như `KT-421c` (`# product halt net: u-mode_exit=0 …`), ns sống tới halt.
    // Đường **không NIC** (ảnh không `product-net`, `guard_selftest` không `-netdev`) giữ nguyên
    // hành vi cũ: rig+nạp **trễ** sau `exec` (`Namesrv::after_exec`).
    // **`KT-892`** (`DM-21b`) — `namesrv` sống **tại chỗ** trong `boot.ns` (`Boot` static), nạp
    // vào `scratch` (`BOOT_LOAD`); không trả `(Namesrv, bool)` theo giá trị (mất bản `Task`).
    #[cfg(feature = "product-fs")]
    let ns_up = crate::proc_namesrv::early(
        platform,
        rig.root,
        SlotRef::new(rig.root, 0),
        net_ram_early,
        &mut boot.ns,
        scratch,
    );
    #[cfg(not(feature = "product-fs"))]
    let _ns_up = false;
    // Một lượt `namesrv` cho khối nạp netsrv (reply của `Call(NS_EP)` phải về trong cùng vòng).
    #[cfg(feature = "product-fs")]
    let mut serve_ns = || boot.ns.serve();
    #[cfg(not(feature = "product-fs"))]
    let mut serve_ns = || {};

    #[cfg(feature = "product-net")]
    let netsrv = match net_ram_early {
        Some(net_ram) => {
            let made = proc_netsrv::boot(
                platform,
                rig.root,
                SlotRef::new(rig.root, 0),
                net_ram,
                ns_up,
                &mut serve_ns,
                &mut boot.net_task,
                scratch,
            );
            match made {
                Some(made) => Some(made),
                None => fail(platform, "load netsrv"),
            }
        }
        None => None,
    };
    let _ = &mut serve_ns;

    // **`Q-3b`** — **endpoint `net` cho shell**: copy cap `Endpoint` request/reply từ cnode
    // **riêng** của `netsrv` (ô 9/15) sang cspace gốc (ô 45/48) — đúng khuôn `fs`/`exec`: server
    // sở hữu object, client giữ **copy** cùng object nên `NBSend` tới đúng người phục vụ. Không
    // có NIC ⇒ `netsrv = None` ⇒ 0 cap; lệnh `nc` của shell trả `InvalidCapability` **có tên**,
    // không chặn vô hạn (fail-closed).
    #[cfg(all(
        feature = "product-net",
        feature = "product-fs",
        feature = "product-exec",
        not(feature = "mut-no-netsrv")
    ))]
    {
        let (req_ok, rep_ok) = match netsrv.as_ref() {
            Some(boot) => core_bridge::with_machine(|m| {
                let req = m
                    .copy(
                        SlotRef::new(boot.rig.cnode, crate::proc_netsrv::NETSRV_SLOT_REQ),
                        SlotRef::new(rig.root, NET_EP_SLOT),
                    )
                    .is_ok();
                let rep = m
                    .copy(
                        SlotRef::new(boot.rig.cnode, crate::proc_netsrv::NETSRV_SLOT_REPLY),
                        SlotRef::new(rig.root, NET_REPLY_SLOT),
                    )
                    .is_ok();
                (req, rep)
            }),
            None => (false, false),
        };
        {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product net: shell ep={} reply={} buf={} buf_pa=0x{:x} req={} rep={}",
                NET_EP_SLOT,
                NET_REPLY_SLOT,
                SHELL_BUF_SLOT,
                shell_buf_pa,
                req_ok as u8,
                rep_ok as u8
            );
        }
        if netsrv.is_some() && !(req_ok && rep_ok) {
            fail(platform, "net: copy cap endpoint cho shell that bai");
        }
    }

    // **`KT-420e`** (`D2-274` §2 Q3) — probe PCI: nạp `pci_probe.elf` (ô [`SLOT_PCI`]) + cspace
    // riêng (`proc_pci::build`: 5 cap ô `35..39` + TCB/SC), chạy **trước** shell một lượt bounded
    // để dòng `# pci:` nằm sớm trong log; fault/hỏng **không** chặn boot (probe là chẩn đoán,
    // cùng chính sách `product-net: no device`) nhưng lỗi **cấp cap** thì `fail()`.
    // **`KT-421c`** — hai cap hạ tầng của netsrv (ô 36/39) để probe **dùng lại** khi có NIC (VM
    // chỉ có 6 khe `Untyped`, boot đã dùng đủ). Không NIC ⇒ `None` (probe tự cấp).
    #[cfg(all(feature = "product-net", not(feature = "mut-no-netsrv")))]
    let net_reuse = netsrv.as_ref().map(|boot| boot.rig.cnode);
    #[cfg(not(all(feature = "product-net", not(feature = "mut-no-netsrv"))))]
    #[allow(unused_variables)]
    let net_reuse: Option<ObjId> = None;
    // **`KT-422c`** — `Untyped` RAM 8 MiB của netsrv (fs + exec dùng lại; ảnh `product-fs`
    // **không** `product-net` ⇒ `None`, đường `proc_fs_srv::arena`).
    #[cfg(all(feature = "product-net", not(feature = "mut-no-netsrv")))]
    let net_ram = netsrv.as_ref().map(|boot| boot.rig.ram);
    #[cfg(not(all(feature = "product-net", not(feature = "mut-no-netsrv"))))]
    #[allow(unused_variables)]
    let net_ram: Option<vifast_core::CapId> = None;

    // **`KT-439`** (`D2-304`) — ảnh **không NIC** (`net_ram_early == None`: không có cả arena
    // netsrv): `fs_qemu` không mượn được `Untyped` RAM 8 MiB nào, còn probe PCI (nạp **trước**)
    // tự cấp hai khe 5/6 ⇒ khe thứ 7 cho FS **không tồn tại**: đo được `# product fs: no device
    // (khong du Untyped 8 MiB khi anh khong NIC)` rồi shell treo tới watchdog 600 s.
    //
    // Cách sửa **không** nới `MAX_UNTYPEDS` (giữ **6**): cấp **một** arena RAM 8 MiB ngay
    // **trước** probe rồi chia sẻ **đúng như đường có NIC** — một cnode trung gian giữ cap arena
    // (ô 36) **và** `Untyped` Device của probe (ô 39); probe + `fs_qemu` đều `copy` từ đó. Tổng
    // vẫn **6/6** khe: core + U0/U1 + U2 + arena RAM + device probe.
    #[cfg(feature = "product-fs")]
    let fs_ram_early: Option<Result<vifast_core::CapId, &'static str>> =
        if net_ram_early.is_none() && fs_device {
            Some(core_bridge::with_machine(proc_fs_srv::arena).map_err(|why| why.reason()))
        } else {
            None
        };
    #[cfg(not(feature = "product-fs"))]
    let fs_ram_early: Option<Result<vifast_core::CapId, &'static str>> = None;
    let _ = &fs_ram_early;

    // Cnode **chia sẻ** của đường không NIC. `None` khi đã có netsrv (nguồn riêng) hoặc khi arena
    // không dựng được (khối FS bên dưới in dòng **có tên** kèm `untypeds=…`).
    #[cfg(all(feature = "product-fs", feature = "product-exec"))]
    let pci_share: Option<ObjId> = fs_ram_early.and_then(|result| result.ok()).map(|ram| {
        core_bridge::with_machine(|m| {
            let cnode = m.add_cnode(crate::proc_pci::PROBE_CNODE_SLOTS);
            m.put_cap(cnode, proc_fs_srv::RAM_UNTYPED_SLOT, ram)
                .expect("KT-439: cap arena chia se (o 36)");
            // `Untyped` Device của probe — **cùng** vùng/cỡ mà `proc_pci::build` tự cấp, nhưng
            // cấp ở đây để probe `copy` được từ cnode chia sẻ (đường có NIC copy từ netsrv).
            let dev = m
                .add_vm_untyped(
                    crate::proc_pci::DEV_ARENA_BASE,
                    crate::proc_pci::DEV_ARENA_BYTES,
                    vifast_plat_riscv64::pci::runtime_bar_base(
                        vifast_plat_riscv64::pci::VirtioKind::Blk,
                    ),
                )
                .expect("KT-439: add_vm_untyped dev probe (khe 6)");
            m.put_cap(cnode, crate::proc_abi::PCI_MMIO_SLOT, dev)
                .expect("KT-439: cap dev probe (o 39)");
            cnode
        })
    });
    #[cfg(not(all(feature = "product-fs", feature = "product-exec")))]
    #[allow(unused_variables)]
    let pci_share: Option<ObjId> = None;

    #[cfg(feature = "product-exec")]
    let pci_probe = if let Err(error) = user::load_init_slot_with_stack_into(
        PCI_PROBE_ELF,
        load_untyped,
        SLOT_PCI,
        user::USER_STACK_PAGES,
        scratch,
    ) {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product pci: load that bai kind={} ({:?}) — chay tiep khong probe",
            error.name(),
            error
        );
        None
    } else {
        // **`KT-892`** (`DM-21b`) — probe đọc ảnh từ `scratch` (`BOOT_LOAD`), `Task` nằm
        // trong static [`PROBE_TASK`] (không local 1.560/2.328 B trong frame boot).
        let loaded = &*scratch;
        if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
            fail(platform, "pci probe: ke hoach nap sai (W^X/cờ)");
        }
        let pci = core_bridge::with_machine(|m| {
            // **`KT-439`** — nguồn cap: netsrv (có NIC) **hoặc** cnode chia sẻ dựng ở trên
            // (không NIC). `None` ⇒ probe tự cấp (ảnh chỉ có `product-exec`).
            proc_pci::build(
                m,
                rig.root,
                SlotRef::new(rig.root, 0),
                loaded.vspace,
                net_reuse.or(pci_share),
            )
        });
        {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product pci: ecam=0x{:x} mmio=0x{:x} ram_untyped=1 pci_mmio=1 irq_ctrl=1 self_vspace=1 shell_slots_empty={} shell_fail_closed={}",
                vifast_plat_riscv64::pci::ECAM_BASE,
                vifast_plat_riscv64::pci::runtime_bar_base(vifast_plat_riscv64::pci::VirtioKind::Blk),
                pci.shell_slots_empty,
                pci.shell_fail_closed() as u8
            );
        }
        let probe = PROBE_TASK.borrow_mut();
        probe.reset(SLOT_PCI);
        probe.adopt_loaded(loaded);
        probe.prime();
        let mut stop = None;
        let mut turns = 0usize;
        for _ in 0..PCI_PROBE_TURNS {
            turns += 1;
            let Some(current) = turn(&mut *probe, pci.tcb_obj) else {
                break;
            };
            stop = Some(current);
            if matches!(current, Stop::Exit { .. } | Stop::Halt { .. } | Stop::Fault) {
                break;
            }
        }
        // **Trả tài nguyên của probe** (VSpace + PageTable + Frame) **trước** khi shell chạy:
        // `load_init_slot` cấp VSpace gốc từ `U1` (arena 4 KiB = đúng một `PageTable`);
        // không trả thì `Tcb.Exec` của shell `Load(Obj(NotEnoughMemory))` (đo `err=3` ở lần
        // boot đầu). `release` là API đã có của loader (`KT-69`).
        probe.loaded.release();
        // **`KT-892`** — `pages` về rỗng sau release (ô static tái dùng; không double-release).
        probe.loaded.reset();
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product pci: probe_turns={} probe_stop={} exit_code={}",
            turns,
            stop_name(stop),
            stop_code(stop)
        );
        Some(pci)
    };
    #[cfg(feature = "product-exec")]
    let _ = &pci_probe;

    // **`KT-422c`/`KT-439`** — nạp `fs_qemu.elf` (driver `virtio-blk` + `vifast-fs` U-mode) vào ô
    // [`proc_fs_srv::SLOT_FS`]: chương trình **sống tới khi shell `Exit`** (vòng
    // `NBRecv → handle → NBSend` thay `proc_fs::FsSvc` của kernel) nên `turn` mỗi vòng chính —
    // không `release()`. `Untyped` RAM 8 MiB của fs dùng cho **cả** `exec`: `U2` chỉ có cửa sổ PA
    // 128 KiB đã dùng 116 KiB (`pa_used=118784`; con 8,5 KiB ⇒ `Load(Obj(NotEnoughMemory))`),
    // cửa sổ 8 MiB còn.
    #[cfg(feature = "product-fs")]
    let mut fs_present = false;
    #[cfg(feature = "product-fs")]
    if fs_device {
        // **`KT-422c`** — ảnh `product-all` đã dùng **6/6** khe `Untyped`: `fs_qemu` **dùng lại**
        // arena RAM 8 MiB — của netsrv khi **có** NIC (khe 5/6), của cnode chia sẻ dựng trước
        // probe khi **không** NIC (`KT-439`). Không cấp được ⇒ **không PANIC**: in dòng **có
        // tên** (`# product fs: no arena (reason=… untypeds=N max=M)`) rồi boot tiếp.
        let fs_early_used = fs_ram_early.is_some();
        let fs_ram_opt: Option<Result<vifast_core::CapId, &'static str>> = match net_ram {
            Some(cap) => Some(Ok(cap)),
            None => fs_ram_early,
        };
        let fs_reuse = net_reuse.or(pci_share);
        match fs_ram_opt {
            Some(Ok(fs_ram)) => {
                boot.fs_ram_cap = Some(fs_ram);
                if fs_early_used {
                    // Bằng chứng **có tên** của đường không NIC: arena lấy từ nguồn chia sẻ và
                    // số khe `Untyped` đang dùng trên trần — `MAX_UNTYPEDS` **không** đổi.
                    let mut w = PlatformWriter(platform);
                    let _ = writeln!(
                        w,
                        "# product fs: arena shared={} untypeds={} max={}",
                        if fs_reuse.is_some() { "probe" } else { "none" },
                        vifast_plat_riscv64::obj::layer().counts().untypeds,
                        vifast_core::vm::MAX_UNTYPEDS
                    );
                }
                // **`KT-892`** (`DM-21b`) — `fs_qemu` ghi ảnh **tại chỗ** vào `boot.fs_task`
                // (`BOOT` static) từ `scratch`; không trả `(Task, FsRig)` theo giá trị.
                if let Some(srv) = proc_fs_srv::boot(
                    platform,
                    rig.root,
                    fs_ram,
                    fs_reuse,
                    &mut boot.fs_task,
                    scratch,
                ) {
                    fs_present = true;
                    boot.fs_cnode = Some(srv.cnode);
                    boot.fs_tcb = Some(srv.tcb_obj);
                }
            }
            Some(Err(reason)) => {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# product fs: no arena (reason={} untypeds={} max={})",
                    reason,
                    vifast_plat_riscv64::obj::layer().counts().untypeds,
                    vifast_core::vm::MAX_UNTYPEDS
                );
            }
            None => {
                // Không có nguồn arena để thử: **vẫn** in dòng có tên (không im lặng, không PANIC).
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# product fs: no arena (reason=no-arena-source untypeds={} max={})",
                    vifast_plat_riscv64::obj::layer().counts().untypeds,
                    vifast_core::vm::MAX_UNTYPEDS
                );
            }
        }
    }

    // **`KT-436b`** — **chỉ** đường nạp sớm (`ns_up`) mới phải copy `NS_EP` (cnode gốc ô 28)
    // sang cnode **FS** ở đây: rig FS dựng **sau** rig namesrv nên `proc_namesrv::load` chưa thấy
    // `fs_cnode`. Đường nạp **trễ** (không NIC: `ns_up == false`) đã copy bên trong `load` rồi —
    // copy lần hai sẽ đụng ô **đã có cap** (`SlotOccupied`) và PANIC oan.
    #[cfg(feature = "product-fs")]
    if ns_up {
        if let Some(cnode) = boot.fs_cnode {
            let shared =
                core_bridge::with_machine(|m| crate::proc_namesrv::share_ns_ep(m, rig.root, cnode));
            if !shared {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(w, "# product ns: copy ns_ep cho fs that bai (fail-closed)");
                fail(platform, "namesrv: copy ns_ep cho fs that bai");
            }
        }
    }

    // **`KT-422c`** — `exec` nạp con bằng **cùng** `Untyped` 8 MiB với fs: `U2` (128 KiB) đã cạn.
    #[cfg(feature = "product-exec")]
    {
        #[cfg(feature = "product-fs")]
        let exec_untyped = boot.fs_ram_cap.unwrap_or(load_untyped);
        #[cfg(not(feature = "product-fs"))]
        let exec_untyped = load_untyped;
        boot.exec_untyped = exec_untyped;
    }
    // **`KT-892`** — `procsrv`/`shell` đã nhận ảnh tại chỗ; `prime` đặt `sp` + `sepc` = entry.
    for task in boot.tasks.iter_mut() {
        task.prime();
    }
    // netsrv đã **chạy xong và tự trả tài nguyên** trong khối nạp của nó (xem trên): vòng chính
    // chỉ còn kiểm `exited` để in evidence halt.
    #[cfg(feature = "product-net")]
    {
        boot.net_device = net_device;
        if let Some(net) = netsrv {
            boot.net_present = true;
            boot.net_rig = Some(net.rig);
            boot.net_exit = net.exit;
        }
    }
    // **`KT-422c`** — fs_qemu **sống** trong vòng chính (không `release()`): mỗi vòng một lượt
    // `NBRecv → handle → NBSend`, đủ để phục vụ mọi lệnh FS của shell + các khối `EXEC_DATA`.
    #[cfg(feature = "product-fs")]
    {
        boot.fs_present = fs_present;
        boot.fs_device = fs_device;
    }
    // **`KT-825`** (`DM-02`) — `termsrv` U-mode: tiến trình **thứ 7** (ô 6) trên `profile-general`
    // (`MAX_PROCS = 12`) chỉ trên ảnh bật feature `term-srv` (`product-general`); `product-smp`
    // KHÔNG bật ⇒ không thêm tiến trình thứ 7 ngoài dự kiến. Ảnh ca đỏ-trước `term-slot-red`
    // (bảng 6 ô, không `profile-general`) dùng **cùng** rig để chứng minh ô 6 bị từ chối.
    // **`KT-886`** (`DM-20`, v0.1-31) — rig app **CNode riêng** ô **11** phải nạp **trước**
    // `termsrv`: `VmObjMeta.owner` là `u8` nên VSpace chỉ được cấp ở khe object < 255; nạp sau
    // `termsrv` (đã ~300 object) thì `Untyped.Retype(VSpace)` trả `NotEnoughMemory`. App `Ready`
    // nhưng chưa có lượt nào tới vòng chính; `attach_bridge` (sau `termsrv`) copy cap bridge
    // sang cnode `termsrv` trước khi vòng chính mở.
    #[cfg(feature = "app-rig")]
    crate::proc_app::boot(
        platform,
        rig.root,
        SlotRef::new(rig.root, 0),
        boot.fs_ram_cap,
        scratch,
    );
    #[cfg(all(
        feature = "product-fs",
        any(feature = "term-srv", feature = "term-slot-red")
    ))]
    crate::proc_termsrv::boot(
        platform,
        rig.root,
        SlotRef::new(rig.root, 0),
        boot.fs_ram_cap,
        fs_present,
        scratch,
    );
    // **`KT-886`** — copy cap bridge (ô 49/50/51) sang cnode `termsrv` sau khi nó nạp xong,
    // trước vòng chính (app chưa chạy). Hỏng ⇒ fail-closed (gỡ cap + `exit(137)` app).
    #[cfg(feature = "app-rig")]
    crate::proc_app::attach_bridge(platform, crate::proc_termsrv::rig_cnode());
    // **`KT-741`** (`DM-16`) — `fsbridge` U-mode: tiến trình thường trú ô **11** trên
    // `profile-general` (feature `fs-bridge` qua `product-general`) dịch `#fsreq` của shell
    // → `fs.vidl` → reply text qua `termsrv`. Chỉ nạp khi `fssrv` đã lên; ảnh ca đỏ-trước
    // `fsbridge-slot-red` (bảng 6 ô) dùng cùng rig để loader từ chối ô 11 (`SlotRange`).
    #[cfg(all(
        feature = "product-fs",
        any(feature = "fs-bridge", feature = "fsbridge-slot-red")
    ))]
    crate::proc_fsbridge::boot(
        platform,
        rig.root,
        SlotRef::new(rig.root, 0),
        boot.fs_ram_cap,
        fs_present,
        scratch,
    );
    user::enable_multitask(true);
}
