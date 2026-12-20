// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-825`** (`DM-02`, Chặng U2) — rig **`proc_termsrv`**: nạp `termsrv_qemu.elf` vào **ô tác
//! vụ thứ 7** (`user::MAX_PROCS` = **12** trên `profile-general`) và chuyển lượt nó trong vòng
//! chạy chính như `procsrv`/`shell`/`namesrv`.
//!
//! # Vì sao là rig kernel, không phải logic dịch vụ
//!
//! Toàn bộ ngữ nghĩa `term.vidl` (`put`/`get`) nằm ở `user/termsrv` (`KT-814`, host test) + chương
//! trình `user/programs/termsrv_qemu.rs` (`#![deny(unsafe_code)]`). Tệp này chỉ **chính sách nền
//! tảng**: cspace riêng + TCB/SC + `Endpoint` dịch vụ + `Reply` + copy `NS_EP` để tiến trình tự
//! `ns.register("term")`, rồi nạp ELF từ `Untyped` RAM của FS/exec (cùng arena 8 MiB —
//! `profile-general` không đốt khe `Untyped` mới) và trả lượt mỗi vòng chính.
//!
//! # Ô `MAX_PROCS` — test đỏ-trước từ tầng kernel
//!
//! [`SLOT`] = **6**. Trên bảng **6 ô** (Mission `product-all` / ảnh ca `term-slot-red`, KHÔNG
//! `profile-general`) `load_init_slot_with_stack` kiểm `slot < MAX_PROCS` (`KT-825`: **kiểm biên
//! trong `user::set_load_slot`**, không còn ánh xạ âm thầm về ô 0 đè bảng dải `procsrv`) ⇒ trả
//! `LoadError::SlotRange` ⇒ dòng `# product term: load that bai kind=SlotRange slot=6 max=6
//! failclos=1`. Trên `profile-general` (`MAX_PROCS = 12`) cùng mã nạp thành công ô 6 ⇒
//! `# product term: u-mode rig … slot=6 max=12 … termsrv=1`. Ca đỏ-trước và ca xanh chạy
//! **cùng** rig, cùng ELF — chỉ khác `MAX_PROCS` (xem `test/boot/term-slot.sh`).
//!
//! # Cspace riêng của `termsrv` (khớp `user/programs/termsrv_qemu.rs`)
//!
//! | ô | cap |
//! |---:|---|
//! | 9 | `Endpoint` **dịch vụ** của `termsrv` (kernel copy sang cnode gốc ô 53 cho `shell`) |
//! | 10 | `Tcb` của chính nó |
//! | 20 | `CNode` self |
//! | 28 | `Endpoint` `NS_EP` (copy từ cnode gốc — `ns.vidl` — **chỉ khi** namesrv đã lên) |
//! | 29 | `Reply` (kernel cài reply cap người gọi `Call` mỗi `Recv`) |
//! | 30 | `SchedContext` |
//! | 31 | `Endpoint` FS (`ep::FS` copy — **KT-742**, chỉ biến thể desktop) |
//! | 32 | `Frame` 4 KiB buffer cap cho `fs.vidl` (`/audit.log` — **KT-742**, chỉ desktop) |
//! | 35 | `VSpace` của chính nó |
//! | 45 | `Frame` IPC buffer (receive window) |
//! | 13..16 | receive window — cap `Frame` buffer của client vào ô 13 |
//! | 53 (cnode **gốc**) | **copy** cùng `Endpoint` dịch vụ cho `shell` (khuôn A1 — hằng tĩnh) |
//!
//! # `KT-740` M2/M3 — server thật + `shell` client (`D2-373`)
//!
//! * **M2**: `termsrv_qemu.rs` `Recv(ô 9, Reply ô 29)` → `Frame.Map` cap `Frame` client (ô 13 →
//!   `0x6060_0000`) → `TermSrv::handle(label, length, mr, Some(stage))` → `Reply::encode()` →
//!   `SYS_SEND(ô 29)`; **luôn** reply (kể cả lỗi decode) và **mỗi request** `Frame.Unmap` +
//!   `CNode.Delete(13)`. `put` ⇒ `drain_output` → `DebugPutStr`; `get` ⇒ chép `value` byte ra
//!   buffer client.
//! * **M3**: `termsrv` là **consumer duy nhất** của ring UART — [`boot`] gọi
//!   `uart_console::attach(loaded.vspace)`; tiến trình vét ring (`Ring::recv` +
//!   `conchan::unpack` → `TermSrv::push_input`) trước mỗi `handle`. `shell` (cfg `shell_termsrv`)
//!   gọi `term.put`/`term.get` qua ô 53 (không đọc ring); vắng `termsrv` ⇒ nó fallback
//!   `DebugPutStr`/ring có tên. **Không** thêm hàng `Endpoint` nào vào `ns_layout::ROWS`/`spec/`
//!   (0 đụng `tools/check-boot-abi.py`); ảnh Mission/KT-825 không bật `term-srv` ⇒ 0 đổi.

use core::fmt::Write;

use vifast_core::{CapId, ObjId, ObjType, SlotRef};
use vifast_plat_common::PlatformWriter;
use vifast_plat_riscv64::user::{load_init_slot_with_stack_into, LoadedInit, Stop};
use vifast_plat_riscv64::{core_bridge, Riscv64Virt};

use crate::proc_abi::{ep, NS_EP, SLOT_CSPACE, TCB_SLOT_SELF};
use crate::proc_rt::Task;

/// ELF U-mode của `termsrv` (`build.rs` dựng khi `profile-general` **hoặc** `term-slot-red`).
/// **`KT-829`**: ảnh `product-desktop` dùng biến thể `termsrv_desktop.elf` (cùng chương trình
/// `termsrv_qemu.rs` biên dịch thêm `--cfg desktop_gpu`: thêm cap GPU/bàn phím + vẽ terminal).
#[cfg(feature = "product-desktop")]
pub static TERMSRV_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/termsrv_desktop.elf"));
#[cfg(not(feature = "product-desktop"))]
pub static TERMSRV_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/termsrv_qemu.elf"));

/// Ô chương trình U-mode của `termsrv` — **ô 6** (7 tác vụ U-mode: `procsrv` 0, `shell` 1,
/// `netsrv` 2, probe 3, `fs_qemu` 4, `namesrv` 5, `termsrv` **6**).
pub const SLOT: usize = 6;

/// Số trang stack U-mode của `termsrv` (2 trang = 8 KiB: `TermSrv` ~1,3 KiB + staging 1 KiB).
/// **`KT-829`**: biến thể desktop giữ thêm mô hình terminal đồ hoạ 80×24 (~12,8 KiB)
/// + trạng thái driver trên stack ⇒ **8 trang** (32 KiB, cùng mức đã đo cho `gpukey_qemu`).
/// **`KT-830`**: **7 trang** — phím desktop thêm chữ vào `termsrv_desktop.elf` đẩy tổng
/// trang nạp qua `MAX_INIT_PAGES=32` (`kind=Image` đo được); 28 KiB vẫn chứa mô hình
/// 12,8 KiB + khung init (đã đo bằng `desktop.sh` xanh).
#[cfg(feature = "product-desktop")]
const STACK_PAGES: usize = 7;
#[cfg(not(feature = "product-desktop"))]
const STACK_PAGES: usize = 2;

/// Cỡ cnode riêng của `termsrv` — 64 ô như cnode gốc (`namesrv` cùng khuôn).
pub const TERMSRV_CNODE_SLOTS: usize = 64;

/// Ô `Endpoint` **dịch vụ** (của chính `termsrv`; `shell` nhận bản copy ở cnode gốc ô 53).
pub const TERMSRV_EP_SLOT: usize = 9;
/// Ô cap **tĩnh** của `Endpoint` dịch vụ trong **cnode gốc** của ảnh (shell/procsrv) — khuôn
/// **A1**: kernel `copy` cap sang ô **53** (ô trống đầu tiên sau `POWER_CTRL_SLOT = 52`; giống
/// `NET_EP_SLOT = 45` ở `proc_boot.rs`). Shell `Call`/`NBSend` tới đây bằng hằng tĩnh — **không**
/// tự `ns.lookup("term")` (hợp đồng **kernel ↔ `shell.elf`** nội bộ ảnh, không phải ABI boot,
/// không thêm hàng `ep`/`spec/`). `KT-740` M2/M3 dùng ô này làm client `term.vidl`.
pub const TERM_EP_SHELL_SLOT: usize = 53;
/// Ô `Reply` — nguồn reply cap của `term.vidl` (`Send(TERMSRV_REPLY_SLOT, …)` — `KT-740` M2/M3).
pub const TERMSRV_REPLY_SLOT: usize = 29;
/// Ô `SchedContext` của `termsrv`.
pub const TERMSRV_SC_SLOT: usize = 30;
/// Ô `VSpace` của chính `termsrv`.
pub const SELF_VSPACE: usize = 35;
/// Ô `Frame` IPC buffer (1 trang) — kernel bind vào TCB để `Recv` đọc receive window.
const SLOT_IPC_FRAME: usize = 45;
/// **`KT-742`** — ô `Endpoint` FS (`ep::FS`) trong cspace của `termsrv_desktop` (client
/// `fs.vidl` ghi audit bền `/audit.log`). Ô **31** trống; ảnh không desktop: 0 đổi.
#[cfg(feature = "product-desktop")]
pub const FS_EP_SLOT: usize = 31;
/// **`KT-742`** — ô `Frame` 4 KiB buffer cap cho `fs.vidl` (ô **32** trống; map tại
/// `0x6070_0000` phía U-mode). Chỉ biến thể desktop.
#[cfg(feature = "product-desktop")]
pub const FS_BUF_SLOT: usize = 32;
/// **`KT-846b`** (`DM-07`) — ô `Endpoint` **request** của `netsrv` (`socket.vidl`) copy từ cnode
/// gốc ô 45 (`proc_boot::NET_EP_SLOT`) vào cspace `termsrv_desktop` (ô **46** trống) để WS
/// server `/ws` mở listener/accept trong guest. Chỉ biến thể desktop.
#[cfg(feature = "product-desktop")]
pub const NET_EP_SLOT: usize = 46;
/// **`KT-846b`** — ô `Endpoint` **reply** của `netsrv` copy từ cnode gốc ô 48
/// (`proc_boot::NET_REPLY_SLOT`) vào ô **47** trống. Chỉ biến thể desktop.
#[cfg(feature = "product-desktop")]
pub const NET_REPLY_SLOT: usize = 47;

/// **`KT-884`** — ô `Endpoint` `ep::PS` **copy** từ cnode gốc (ô 5) vào cspace của
/// `termsrv_desktop` (ô **33** trống): termsrv gửi `PS_REQ_TERM` để lấy bảng TCB **thật** cho
/// panel Processes. Không thêm endpoint mới vào `ns_layout`/`spec/` — chỉ copy cap có sẵn.
#[cfg(feature = "product-desktop")]
pub const PS_EP_SLOT: usize = 33;
/// **`KT-884`** — ô `Endpoint` reply **riêng** của termsrv cho `PS_REPLY` (ô **34** trống).
#[cfg(feature = "product-desktop")]
pub const PS_REPLY_SLOT: usize = 34;
/// **`KT-884`** — ô trong **cnode gốc** giữ cap của endpoint reply riêng đó để kernel
/// `nb_send` `PS_REPLY` cho termsrv. Ô **60** trống (58 = fsbridge, 54..57 = arena spawn pool
/// — **không** được đụng; 59..63 trống). Kernel **không** trả lời vào `ep::REPLY` (ô 4) cho
/// termsrv ⇒ không tranh message với shell/procsrv.
#[cfg(feature = "product-desktop")]
pub const PS_REPLY_ROOT_SLOT: usize = 60;
/// **`KT-884`** — nhãn nội bộ ảnh `PS_REQ_TERM`: termsrv xin bảng TCB như `PS_REQ` của shell
/// nhưng reply đi endpoint riêng. **Không** phải ABI/`spec/` (nhãn ảnh, kế `KILL_RESULT=0x609`).
#[cfg(feature = "product-desktop")]
pub const PS_REQ_TERM: u64 = 0x60A;

/// **`KT-840`** — ô `Frame` 4 KiB **DMA tablet** (ô **44** trống; map tại `0x50A0_0000` phía
/// U-mode). BAR tablet nằm trong Frame bàn phím (slot 40, leaf Input + 64 KiB) ⇒ chỉ thêm DMA.
#[cfg(feature = "product-desktop")]
pub const TABLET_DMA_SLOT: usize = 44;

/// **`KT-882`** (`DM-19`, v0.1-28) — ô cap `Untyped` **Device** của `virtio-rng` trong cspace
/// `termsrv_desktop` (ô **48** trống; là `BootCaps.pci_mmio` của driver `vifast-rngsrv`).
/// Driver `Rngsrv::new` tự `Retype(Frame, 21)` BAR từ cap này (leaf 5 cửa sổ MMIO64, kernel
/// gán BAR bằng `pci::init_for_at_bars(VirtioKind::Rng, ...)`) — **không** thêm `Frame` BAR
/// vào cspace và **không** nới `MAX_UNTYPEDS`.
#[cfg(feature = "product-desktop")]
pub const RNG_DEV_SLOT: usize = 48;
/// Arena byte **thật** (không ghi) của `Untyped` Device RNG — nằm sau mọi PA window của ảnh
/// desktop (`fs` PA kết thúc `0x8340_0000`; `gpu` bắt đầu `0x84F0_0000`). `Untyped` Device chỉ
/// dùng cửa sổ PA nhãn (`Retype(Frame, 21)`) nên vùng này chỉ để thoả hình dạng `Untyped`.
#[cfg(feature = "product-desktop")]
const RNG_DEV_ARENA_BASE: u64 = 0x8360_0000;
/// Cỡ arena `pci_mmio` RNG: 4 KiB (`Untyped` cần một trang byte).
#[cfg(feature = "product-desktop")]
const RNG_DEV_ARENA_BYTES: u32 = 4096;

/// Trạng thái runtime của tác vụ thứ 7 (đặt vào static ở [`boot`], đọc bởi [`serve`]/[`halt`]).
struct TermRt {
    task: Task,
    tcb: ObjId,
    /// **`KT-886`** — object CNode riêng của `termsrv` (để `proc_app` copy cap bridge vào ô
    /// 49/50/51 cho gateway `KT-870`; `0` khi chưa nạp).
    #[cfg(feature = "app-rig")]
    cnode: ObjId,
    /// Mã `Exit`/`Fault`/`Halt` (`None` = còn sống tới halt — bình thường: server thường trú).
    exit: Option<u64>,
    /// **`KT-892`** (`DM-21b`) — `true` ⇔ [`boot`] đã nạp xong và đặt `task` (trước đây là
    /// `Option<TermRt>`; nay `Task` nằm **tại chỗ** trong static, cờ này thay `Some`).
    present: bool,
}

impl TermRt {
    /// **`KT-892`** — rỗng **const** cho `McsLock::new` (mọi trường 0 ⇒ `.bss`).
    const fn empty() -> Self {
        Self {
            task: Task::empty(0),
            tcb: 0,
            #[cfg(feature = "app-rig")]
            cnode: 0,
            exit: None,
            present: false,
        }
    }
}

/// Runtime của `termsrv` — **một** tác vụ (cùng khuôn `procsrv` của `KT-473c`).
///
/// **`KT-892`** (`DM-21b`) — `Task` nằm **tại chỗ** trong static (`TermRt::empty`), không còn
/// `Option<TermRt>`/`Task::new(SLOT, loaded, tf)` trên stack lúc nạp.
static TERM: vifast_sync::McsLock<TermRt> = vifast_sync::McsLock::new(TermRt::empty());

/// Kết quả dựng rig (chỉ chẩn đoán/đối chiếu ô).
pub struct TermsrvRig {
    /// **`KT-886`** — object CNode riêng của `termsrv` (đích copy cap bridge của `proc_app`).
    #[cfg(feature = "app-rig")]
    pub cnode: ObjId,
    /// Object TCB của `termsrv` (để `turn`).
    pub tcb_obj: ObjId,
    /// **`KT-742`** — đã cấp đủ `FS_EP_SLOT` + `FS_BUF_SLOT` (chỉ biến thể desktop) để client
    /// `fs.vidl` của `termsrv_desktop` ghi audit bền. `false` = fail-soft (rig vẫn sống, sink
    /// audit không được cài).
    #[cfg(feature = "product-desktop")]
    pub fs_audit: bool,
    /// **`KT-846b`** — đã copy đủ `Endpoint` request/reply của `netsrv` (ô 46/47) để
    /// `termsrv_desktop` gọi `socket.vidl` (`/ws` trực tiếp). `false` = fail-soft (desktop vẫn
    /// chạy, U-mode tự tắt WS và in `# [UIGW] ws listen port=8080 ok=0`).
    #[cfg(feature = "product-desktop")]
    pub ws_net: bool,
    /// **`KT-884`** — đã copy `ep::PS` (ô 33) + cấp endpoint reply riêng (ô 34, bản sao ở cnode
    /// gốc ô 60) cho nguồn process thật. `false` = fail-soft (U-mode tự tắt refresh Processes).
    #[cfg(feature = "product-desktop")]
    pub proc_ps: bool,
}

/// Dựng cspace riêng + TCB/SC cho `termsrv` (khuôn `proc_namesrv::build`).
///
/// * `root` — CNode gốc (nguồn `NS_EP` ô 28 + `SchedControl` `ep::CTL`);
/// * `us` — cap `Untyped` core (cùng nguồn byte với procsrv/shell/namesrv);
/// * `vspace` — cap `VSpace` do loader trả;
/// * `ipc_frame` — cap `Frame` của trang IPC buffer loader đã map.
///
/// `None` ⇔ có bước cấp cap hỏng — **fail-closed**, caller in `# product term: rig=0` rồi chạy
/// tiếp **không** `termsrv` (không PANIC, không nửa đường).
pub fn build(
    m: &mut vifast_plat_riscv64::KernelMachine,
    root: ObjId,
    us: SlotRef,
    vspace: CapId,
    ipc_frame: CapId,
    fs_present: bool,
    fs_frame: Option<CapId>,
    #[cfg(feature = "product-desktop")] gpu_present: bool,
    #[cfg(feature = "product-desktop")] input_present: bool,
    #[cfg(feature = "product-desktop")] tablet_present: bool,
    #[cfg(feature = "product-desktop")] ram: CapId,
    #[cfg(feature = "product-desktop")] rng_dev: Option<CapId>,
) -> Option<TermsrvRig> {
    // (1) CNode riêng 64 ô + cspace self.
    let cnode = m.add_cnode(TERMSRV_CNODE_SLOTS);
    let self_cap = m.root_cap(cnode);
    m.put_cap(cnode, SLOT_CSPACE, self_cap).ok()?;
    m.put_cap(cnode, SELF_VSPACE, vspace).ok()?;
    // **`KT-829`** — cap thiết bị **chỉ trên ảnh desktop**: khi `termsrv_desktop` chạy, nó tự
    // mở cả `virtio-gpu` lẫn `virtio-keyboard` (khuôn `gpukey_qemu`): ECAM + `IrqControl` +
    // `Untyped` RAM luôn có (chương trình dò thiết bị qua ECAM rồi tự rút về serial-only khi
    // vắng); `Frame` BAR/DMA chỉ đặt khi kernel đã gán BAR thành công (`gpu_present`/
    // `input_present` từ [`boot`]). Ô **36..40, 43** đều trống trong cspace của `termsrv`
    // (đang dùng 9,10,13..16,20,28,29,30,35,45) ⇒ 0 đụng bố cục cũ. Ảnh không desktop: 0 đổi.
    #[cfg(feature = "product-desktop")]
    {
        m.put_cap(cnode, crate::proc_gpu::RAM_UNTYPED_SLOT, ram)
            .ok()?;
        let irq_obj = m.add_kernel_object(ObjType::IrqControl);
        let irq_cap = m.root_cap(irq_obj);
        m.put_cap(cnode, crate::proc_gpu::IRQ_CTRL_SLOT, irq_cap)
            .ok()?;
        let ecam = m
            .add_boot_frame(vifast_plat_riscv64::pci::ECAM_BASE, 21)
            .ok()?;
        m.put_cap(cnode, crate::proc_gpu::PCI_ECAM_SLOT, ecam)
            .ok()?;
        if gpu_present {
            let bar = m.add_boot_frame(crate::proc_gpu::dev_pa_base(), 21).ok()?;
            m.put_cap(cnode, crate::proc_gpu::PCI_MMIO_SLOT, bar).ok()?;
            let dma = m.add_boot_frame(crate::proc_gpu::DMA_FRAME_PA, 21).ok()?;
            m.put_cap(cnode, crate::proc_gpu::DMA_FRAME_SLOT, dma)
                .ok()?;
        }
        if input_present {
            let bar = m
                .add_boot_frame(crate::proc_gpu::input_bar_leaf_base(), 21)
                .ok()?;
            m.put_cap(cnode, crate::proc_gpu::INPUT_BAR_FRAME_SLOT, bar)
                .ok()?;
            // KT-831: cấp sẵn frame DMA bàn phím (4 KiB) như boot frame — tránh retype
            // runtime từ RAM untyped (tránh phụ thuộc ngân sách untyped).
            let input_dma = m
                .add_boot_frame(crate::proc_gpu::INPUT_DMA_FRAME_PA, 12)
                .ok()?;
            m.put_cap(cnode, 41, input_dma).ok()?;
        }
        if tablet_present {
            // **`KT-840`** — DMA 4 KiB cho tablet (ô 44 trống); BAR của nó ở trong Frame 2 MiB
            // của bàn phím (slot 40, leaf Input + `TABLET_BAR_OFFSET`).
            let tablet_dma = m
                .add_boot_frame(crate::proc_gpu::TABLET_DMA_FRAME_PA, 12)
                .ok()?;
            m.put_cap(cnode, TABLET_DMA_SLOT, tablet_dma).ok()?;
        }
        if let Some(rng_dev) = rng_dev {
            // **`KT-882`** (`DM-19`) — `Untyped` Device cho `virtio-rng`: cấp **sớm** ở
            // [`boot`] (trước khi loader cấp ~100 object cho `termsrv`). Lý do: `Meta.untyped`
            // của General là `u8` (chỉ số object của `Untyped` chủ) ⇒ `Untyped` tạo sau object
            // #256 không thể `Retype(Frame)` (bị `NotEnoughMemory` ở `push_meta`) — xem
            // `vm/single.rs::retype_vm_frame`. `ram` (arena GPU) cũng vì thế được cấp sớm.
            // PA nhãn = `bar_base(Rng)` (đã gán ở [`open_desktop_devices`], leaf 5 MMIO64).
            m.put_cap(cnode, RNG_DEV_SLOT, rng_dev).ok()?;
        }
    }
    // (2) `NS_EP` — copy từ cnode gốc ô 28 để tiến trình tự `ns.register("term")`.
    // **`KT-740` M2** — `NS_EP` **chỉ có** khi `namesrv` đã lên sớm (ảnh có NIC): ảnh không NIC
    // nạp `namesrv` **trễ** sau `exec` (`proc_namesrv::early` không gọi `rig`) ⇒ ô 28 **rỗng**
    // lúc nạp `termsrv`. Khi đó **không** copy (cnode `termsrv` ô 28 rỗng ⇒ `Call(NS_EP)` trả
    // `InvalidCapability` ngay, tiến trình in `# term: ns=absent (khong dang ky)`) nhưng `termsrv`
    // **vẫn** nạp + phục vụ `term.vidl` qua ô 9 (khuôn A1 — `shell` gọi ô 53). Không fail-closed
    // cả rig vì thiếu tên: `shell` trên ảnh `--negative no-net` vẫn cần terminal hoạt động.
    if m.cap_at(root, NS_EP).is_ok() {
        m.copy(SlotRef::new(root, NS_EP), SlotRef::new(cnode, NS_EP))
            .ok()?;
    }
    // **`KT-742`** (B3a) — `FS_EP` (ô 31) + `Frame` 4 KiB buffer (ô 32) cho client `fs.vidl`
    // của `termsrv_desktop` (audit bền `/audit.log`). **Fail-soft**: lỗi copy/put **không**
    // làm rig `None` (mất terminal); chỉ để ô trống, `fs_audit = 0` và U-mode tự phát hiện
    // map/Call lỗi để không cài sink audit. Ảnh không desktop: 0 đổi.
    #[cfg(feature = "product-desktop")]
    let mut fs_audit = false;
    #[cfg(feature = "product-desktop")]
    {
        if fs_present {
            let ep_ok = m
                .copy(SlotRef::new(root, ep::FS), SlotRef::new(cnode, FS_EP_SLOT))
                .is_ok();
            let frame_ok = match fs_frame {
                Some(frame) => m.put_cap(cnode, FS_BUF_SLOT, frame).is_ok(),
                None => false,
            };
            fs_audit = ep_ok && frame_ok;
        }
    }
    #[cfg(not(feature = "product-desktop"))]
    {
        let _ = (fs_present, fs_frame);
    }
    // **`KT-846b`** (`DM-07`) — `Endpoint` request/reply của `netsrv` (`socket.vidl`) cho
    // `termsrv_desktop`: copy từ cnode gốc (ô 45/48 — `proc_boot::NET_EP_SLOT`/
    // `NET_REPLY_SLOT`) sang cnode riêng (ô 46/47 trống). **Fail-soft**: vắng netsrv/ô nguồn
    // rỗng ⇒ ô đích trống, `ws_net = 0`, U-mode tắt WS; rig terminal vẫn chạy. Ảnh không
    // desktop: 0 đổi.
    #[cfg(feature = "product-desktop")]
    let mut ws_net = false;
    #[cfg(feature = "product-desktop")]
    {
        let ep_ok = m
            .copy(SlotRef::new(root, 45), SlotRef::new(cnode, NET_EP_SLOT))
            .is_ok();
        let rep_ok = m
            .copy(SlotRef::new(root, 48), SlotRef::new(cnode, NET_REPLY_SLOT))
            .is_ok();
        ws_net = ep_ok && rep_ok;
    }
    // **`KT-884`** — nguồn **process thật** cho panel Processes của `termsrv_desktop`:
    // (a) copy `ep::PS` (ô 5 cnode gốc → ô 33) để gửi `PS_REQ_TERM` (kernel đã phục vụ
    //     `PS_REQ` trên endpoint này, đọc `Machine::tcb_state` thật);
    // (b) retype **một** `Endpoint` reply riêng (ô 34; bản sao ở cnode gốc ô 60 cho kernel
    //     `nb_send`) — kernel trả `PS_REPLY` vào đây nên không đụng `ep::REPLY` (ô 4) mà
    //     shell/procsrv đang chờ. **Fail-soft**: lỗi ⇒ ô trống + `proc_ps = 0`; U-mode tự tắt
    //     refresh, rig terminal vẫn chạy. Ảnh không desktop: 0 đổi.
    #[cfg(feature = "product-desktop")]
    let mut proc_ps = false;
    #[cfg(feature = "product-desktop")]
    if m.cap_at(root, ep::PS).is_ok() {
        let ep_ok = m
            .copy(SlotRef::new(root, ep::PS), SlotRef::new(cnode, PS_EP_SLOT))
            .is_ok();
        let reply_ok = match m.retype(us, ObjType::Endpoint, 0, 0) {
            Ok(cap) => {
                m.put_cap(cnode, PS_REPLY_SLOT, cap).is_ok()
                    && m.copy(
                        SlotRef::new(cnode, PS_REPLY_SLOT),
                        SlotRef::new(root, PS_REPLY_ROOT_SLOT),
                    )
                    .is_ok()
            }
            Err(_) => false,
        };
        proc_ps = ep_ok && reply_ok;
    }
    // (3) `Endpoint` dịch vụ (client sẽ nhận qua `ns.lookup`) + `Reply` cho reply cap.
    let service = m.retype(us, ObjType::Endpoint, 0, 0).ok()?;
    m.put_cap(cnode, TERMSRV_EP_SLOT, service).ok()?;
    let reply = m.retype(us, ObjType::Reply, 0, 0).ok()?;
    m.put_cap(cnode, TERMSRV_REPLY_SLOT, reply).ok()?;
    // (4) TCB + SchedContext.
    let tcb_cap = m.retype(us, ObjType::Tcb, 0, 0).ok()?;
    m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap).ok()?;
    let sc_cap = m.retype(us, ObjType::SchedContext, 0, 0).ok()?;
    m.put_cap(cnode, TERMSRV_SC_SLOT, sc_cap).ok()?;
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    let tcb_obj = m.cap_obj(tcb_cap).ok()?;
    // (5) IPC buffer + cspace cho TCB.
    m.put_cap(cnode, SLOT_IPC_FRAME, ipc_frame).ok()?;
    m.tcb_configure_with_ipc_buffer(
        tcb,
        Some(SlotRef::new(cnode, SLOT_CSPACE)),
        Some((
            SlotRef::new(cnode, SLOT_IPC_FRAME),
            vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA,
        )),
    )
    .ok()?;
    m.sched_control_configure(
        SlotRef::new(root, ep::CTL),
        SlotRef::new(cnode, TERMSRV_SC_SLOT),
        1_000,
        10_000,
    )
    .ok()?;
    m.set_sched_params(tcb, Some(SlotRef::new(cnode, TERMSRV_SC_SLOT)))
        .ok()?;
    // Ưu tiên thấp hơn shell/namesrv: `termsrv` phục vụ nền, `turn()` của vòng chính vẫn xoay
    // đều. Không phải ngưỡng thời gian.
    m.tcb_set_priority(tcb, 6, 10).ok()?;
    // **`KT-825`** (khuôn **A1**) — copy cap dịch vụ sang **cnode gốc** ô `53` cho shell (client
    // tĩnh của `KT-740` M2/M3; không tự `ns.lookup`). Cùng object, hai cspace — fail-closed nếu
    // ô 53 đã bị chiếm (`copy` lỗi ⇒ rig `None`). Đặt **cuối** (sau mọi bước cấp cap có thể
    // hỏng): nếu rig hỏng sớm hơn thì ô 53 **không** có cap `Endpoint` không ai phục vụ (client
    // `Call` sẽ chặn vô hạn); `boot` xoá ô 53 nếu `start_tcb`/`build` hỏng sau bước này.
    m.copy(
        SlotRef::new(cnode, TERMSRV_EP_SLOT),
        SlotRef::new(root, TERM_EP_SHELL_SLOT),
    )
    .ok()?;
    m.start_tcb(tcb_obj).ok()?;
    Some(TermsrvRig {
        #[cfg(feature = "app-rig")]
        cnode,
        tcb_obj,
        #[cfg(feature = "product-desktop")]
        fs_audit,
        #[cfg(feature = "product-desktop")]
        ws_net,
        #[cfg(feature = "product-desktop")]
        proc_ps,
    })
}

/// **`KT-829`** — gán BAR cho `virtio-gpu` + `virtio-keyboard` ở S-mode (fail-soft):
/// trả `(gpu_ok, input_ok)` để [`build`] chỉ đặt `Frame` BAR/DMA cho thiết bị gán được.
/// Thiết bị vắng (`NoDevice`) hay gán hỏng đều **không** chặn nạp `termsrv` — chương trình
/// desktop tự dò qua ECAM và rút về serial-only; dòng evidence phân biệt từng trạng thái.
#[cfg(feature = "product-desktop")]
fn open_desktop_devices(platform: &Riscv64Virt) -> (bool, bool, bool, bool) {
    use vifast_plat_riscv64::pci::{assign_at_for, init_for_at_bars, PciError, VirtioKind};
    let gpu = crate::proc_gpu::open();
    let input = crate::proc_input::open_bars(assign_at_for(VirtioKind::Input));
    // **`KT-840`** — thiết bị input thứ hai (tablet), fail-soft: vắng ⇒ desktop không con trỏ.
    let tablet = crate::proc_input::open_tablet();
    // **`KT-882`** (`DM-19`) — gán BAR cho `virtio-rng` ở S-mode (leaf 5 MMIO64; firmware-less
    // `rv`). Vắng thiết bị ⇒ `nodev` + chạy tiếp (U-mode báo `no device`, auth từ chối mint);
    // có thiết bị mà gán BAR hỏng ⇒ fail-closed có tên (cùng chính sách `proc_rng::open`).
    let rng = match init_for_at_bars(VirtioKind::Rng, assign_at_for(VirtioKind::Rng)) {
        Ok(_) => Ok(()),
        Err(fail) if fail.error == PciError::NoDevice => Err("nodev"),
        Err(fail) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(w, "# product term: desktop rng={}", fail.error.name());
            crate::proc_rt::fail(platform, fail.error.name());
        }
    };
    let gpu_text = match &gpu {
        Ok(()) => "open",
        Err(crate::proc_gpu::GpuOpenError::NoDevice) => "nodev",
        Err(crate::proc_gpu::GpuOpenError::Device(why)) => why,
    };
    let input_text = match &input {
        Ok(()) => "open",
        Err(crate::proc_input::InputOpenError::NoDevice) => "nodev",
        Err(e) => e.reason(),
    };
    let tablet_text = match &tablet {
        Ok(()) => "open",
        Err(crate::proc_input::InputOpenError::NoDevice) => "nodev",
        Err(e) => e.reason(),
    };
    let rng_text = match &rng {
        Ok(()) => "open",
        Err(text) => *text,
    };
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product term: desktop gpu={} input={}",
        gpu_text, input_text
    );
    let _ = writeln!(w, "# product term: desktop tablet={}", tablet_text);
    let _ = writeln!(w, "# product term: desktop rng={}", rng_text);
    (gpu.is_ok(), input.is_ok(), tablet.is_ok(), rng.is_ok())
}

/// Nạp `termsrv` vào ô [`SLOT`] (**ô 6**) — gọi **một lần** trong `proc_boot::boot`.
///
/// Thứ tự kiểm **quan trọng** (test đỏ-trước): (1) arena; (2) loader — bên trong
/// `load_init_slot_with_stack`, `set_load_slot(slot)` **từ chối** `slot >= MAX_PROCS` ⇒
/// `LoadError::SlotRange` (dòng `kind=SlotRange slot=6 max=6 failclos=1`, **trước** khi cấp
/// VSpace/Frame; không đè bảng dải ô 0); (3) W^X/cờ; (4) trang IPC buffer; (5) rig. Mọi nhánh
/// hỏng đều **in có tên** rồi chạy tiếp — không PANIC, không treo.
pub fn boot(
    platform: &Riscv64Virt,
    root: ObjId,
    us: SlotRef,
    arena: Option<CapId>,
    fs_present: bool,
    scratch: &mut LoadedInit,
) {
    // Ảnh không desktop (`term-srv`/`term-slot-red`) không có client `fs.vidl` ⇒ tham số chỉ
    // để khớp chữ ký gọi; ảnh desktop dùng ngay bên dưới.
    #[cfg(not(feature = "product-desktop"))]
    let _ = fs_present;
    let max = vifast_plat_riscv64::user::MAX_PROCS;
    let Some(arena) = arena else {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product term: load that bai kind=NoArena slot={} max={} failclos=1",
            SLOT, max
        );
        return;
    };
    // **`KT-882`** — gán BAR thiết bị và cấp hai `Untyped` (arena GPU + `virtio-rng` Device)
    // **trước** khi loader `termsrv` cấp ~100 object: `Meta.untyped` của General là `u8` (chỉ số
    // object của `Untyped` chủ), nên `Untyped` tạo sau object #256 không `Retype(Frame)` được
    // (`push_meta` trả `NotEnoughMemory`). Cùng lý do `proc_gpu::arena` (ô 36) được dời lên đây.
    #[cfg(feature = "product-desktop")]
    let (gpu_present, input_present, tablet_present, rng_present) = open_desktop_devices(platform);
    #[cfg(feature = "product-desktop")]
    let early_caps = core_bridge::with_machine(|m| {
        let ram = crate::proc_gpu::arena(m).ok()?;
        let rng_dev = if rng_present {
            Some(
                m.add_vm_untyped(
                    RNG_DEV_ARENA_BASE,
                    RNG_DEV_ARENA_BYTES,
                    vifast_plat_riscv64::pci::bar_base(vifast_plat_riscv64::pci::VirtioKind::Rng),
                )
                .ok()?,
            )
        } else {
            None
        };
        Some((ram, rng_dev))
    });
    // **`KT-892`** (`DM-21b`) — nạp **tại chỗ** vào `scratch` (`BOOT_LOAD`), không trả
    // `LoadedInit` 1.256/2.024 B theo giá trị; `TERM.task` chỉ nhận ảnh sau mọi kiểm đạt.
    if let Err(error) =
        load_init_slot_with_stack_into(TERMSRV_ELF, arena, SLOT, STACK_PAGES, scratch)
    {
        // `SlotRange` (`KT-825`): `slot >= MAX_PROCS` — loader từ chối **trước khi** cấp
        // VSpace/Frame (`user::set_load_slot` trả `false`), không đè bảng dải ô 0.
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product term: load that bai kind={} slot={} max={} failclos=1 detail={:?}",
            error.name(),
            SLOT,
            max,
            error
        );
        return;
    }
    let loaded = &mut *scratch;
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product term: ke hoach nap sai (W^X/co) — khong chay termsrv"
        );
        loaded.release();
        return;
    }
    let mut ipc = None;
    for index in 0..loaded.pages.len() {
        if loaded.pages.va(index) == vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA {
            ipc = Some(loaded.pages.cap(index));
            break;
        }
    }
    let Some(ipc) = ipc else {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product term: thieu trang IPC buffer — khong chay termsrv"
        );
        loaded.release();
        return;
    };
    // **`KT-740` M3** — `termsrv` là **consumer duy nhất** của ring UART (`VA_CON_RING`): kernel
    // map Frame ring vào **VSpace của nó** (khuôn `proc_boot.rs`: `uart_console::attach` cho
    // shell). `shell` (`shell_termsrv`) **không** đọc ring nữa mà `term.get` qua `termsrv`.
    // Hỏng map ⇒ fail-closed **có tên** (không nửa đường: shell rơi về fallback ring/DebugPutStr).
    let ring_mapped = vifast_plat_riscv64::uart_console::attach(loaded.vspace);
    if !ring_mapped {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product term: ring attach that bai (VA_CON_RING) — khong chay termsrv"
        );
        loaded.release();
        return;
    }
    // **`KT-742`** (B3a) — ảnh desktop: retype 1 `Frame` 4 KiB từ arena (khuôn
    // `proc_fsbridge.rs:263-277`) làm buffer cap `fs.vidl` (ô 32). Hỏng ⇒ `fs_frame = None`
    // (**fail-soft**, có evidence); rig vẫn dựng, U-mode không cài sink audit.
    #[cfg(feature = "product-desktop")]
    let fs_frame = if fs_present {
        match vifast_plat_riscv64::obj::layer().retype(arena, vifast_core::vm::ObjKind::Frame, 12) {
            Ok(cap) => Some(cap),
            Err(_) => {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# product term: fs audit frame retype that bai (fail-soft)"
                );
                None
            }
        }
    } else {
        None
    };
    #[cfg(feature = "product-desktop")]
    let built = match early_caps {
        Some((ram, rng_dev)) => core_bridge::with_machine(|m| {
            build(
                m,
                root,
                us,
                loaded.vspace,
                ipc,
                fs_present,
                fs_frame,
                gpu_present,
                input_present,
                tablet_present,
                ram,
                rng_dev,
            )
        }),
        None => None,
    };
    #[cfg(not(feature = "product-desktop"))]
    let built =
        core_bridge::with_machine(|m| build(m, root, us, loaded.vspace, ipc, fs_present, None));
    let Some(built) = built else {
        // **`KT-740` M2** — rig hỏng: xoá cap `Endpoint` ở cnode gốc ô 53 (nếu `build` đã kịp
        // copy trước `start_tcb`) để `shell` gọi ô 53 nhận `InvalidCapability` **ngay** (rơi
        // về `DebugPutStr`/ring) thay vì chặn vô hạn trên endpoint không có server.
        let _ = core_bridge::with_machine(|m| m.delete(SlotRef::new(root, TERM_EP_SHELL_SLOT)));
        let mut w = PlatformWriter(platform);
        let _ = writeln!(w, "# product term: rig=0 failclos=1");
        loaded.release();
        return;
    };
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product term: u-mode rig ep={} tcb={} slot={} max={} mappings={} termsrv=1 shell_ep={}",
            TERMSRV_EP_SLOT,
            built.tcb_obj,
            SLOT,
            max,
            vifast_plat_riscv64::obj::layer().counts().mappings,
            TERM_EP_SHELL_SLOT
        );
        let _ = writeln!(
            w,
            "# product term: ring va=0x{:x} mapped=1 (consumer duy nhat = termsrv)",
            vifast_plat_riscv64::uart_console::VA_CON_RING
        );
        #[cfg(feature = "product-desktop")]
        {
            let _ = writeln!(
                w,
                "# product term: fs audit ep={} frame={} caps={}",
                FS_EP_SLOT, FS_BUF_SLOT, built.fs_audit as u8
            );
            let _ = writeln!(
                w,
                "# product term: ws net ep={} reply={} caps={}",
                NET_EP_SLOT, NET_REPLY_SLOT, built.ws_net as u8
            );
            let _ = writeln!(
                w,
                "# product term: proc ps ep={} reply={} caps={}",
                PS_EP_SLOT, PS_REPLY_SLOT, built.proc_ps as u8
            );
        }
    }
    // **`KT-892`** — `Task` nhận ảnh **tại chỗ** trong static `TERM` (`reset` → `adopt_loaded`
    // → `prime` = SP + `sepc = entry`), không `Task::new(SLOT, loaded, tf)` trên stack. Chỉ đặt
    // `present = true` sau khi mọi kiểm/rig đã đạt (nhánh hỏng phía trên đã `release` scratch).
    let mut guard = TERM.lock();
    guard.task.reset(SLOT);
    guard.task.adopt_loaded(loaded);
    guard.task.prime();
    guard.tcb = built.tcb_obj;
    #[cfg(feature = "app-rig")]
    {
        guard.cnode = built.cnode;
    }
    guard.exit = None;
    guard.present = true;
}

/// **`KT-886`** — object CNode riêng của `termsrv` nếu đã nạp (`None` khi rig hỏng/vắng).
///
/// `proc_app` dùng để copy ba cap bridge (ô 49/50/51) sang cnode `termsrv` cho gateway
/// `KT-870`; không lộ cnode này ra U-mode/ABI.
#[cfg(feature = "app-rig")]
pub fn rig_cnode() -> Option<ObjId> {
    let guard = TERM.lock();
    if guard.present && guard.cnode != 0 {
        Some(guard.cnode)
    } else {
        None
    }
}

/// Một lượt `turn` cho `termsrv` (gọi trong vòng chính, sau `ns.serve()` để `Call(NS_EP)` của nó
/// được `namesrv` trả lời ở vòng kế). `Yield`/`Blocked`/`Preempt`/`None` = bình thường.
pub fn serve() {
    let mut guard = TERM.lock();
    if !guard.present || guard.exit.is_some() {
        return;
    }
    let TermRt {
        task,
        tcb,
        #[cfg(feature = "app-rig")]
            cnode: _,
        exit,
        present: _,
    } = &mut *guard;
    match crate::proc_rt::turn(task, *tcb) {
        Some(Stop::Exit { code }) => *exit = Some(code),
        Some(Stop::Fault) => *exit = Some(u64::MAX),
        Some(Stop::Halt { .. }) => *exit = Some(u64::MAX - 1),
        _ => {}
    }
}

/// Dòng halt: `termsrv` có mặt (`ran=1`) và đã thoát hay chưa (`-1` = chưa — bình thường).
pub fn halt(platform: &Riscv64Virt) {
    let guard = TERM.lock();
    let exit = guard.exit.map(|code| code as i64).unwrap_or(-1);
    let ran = guard.present as u8;
    let max = vifast_plat_riscv64::user::MAX_PROCS;
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product halt term: u-mode_exit={} ran={} slot={} max={}",
        exit, ran, SLOT, max
    );
}
