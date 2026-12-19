// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-422c`** (`D2-271`/`D2-274` R2/R4, `D2-275` Q5) — `fs_qemu.elf`: **driver `virtio-blk` +
//! hệ thống tệp chạy hoàn toàn ở U-mode** trên ảnh sản phẩm/kiểm riscv64 thật.
//!
//! # Vì sao chương trình này tồn tại
//!
//! `KT-422c` xoá `virtio_blk.rs` khỏi `v2/kernel/`, xoá `proc_fs.rs` và gỡ `vifast-fs`/`vifast-vfs`
//! khỏi `v2/kernel/*/Cargo.toml`. Từ đây, **không** còn dòng nào của kernel đọc/ghi đĩa: chương
//! trình này là **toàn bộ** đường FS của ảnh — driver PCI ⇒ BAR ⇒ DMA ⇒ virtqueue
//! (`vifast-blksrv`), volume (`vifast-fs` qua `vifast-fssrv::SectorDisk`), và vòng phục vụ giao
//! thức FS mà shell U-mode đang nói (`OP_*` / `FS_REQ` / `FS_REPLY`, bố cục MR ở `proc_fs` cũ).
//!
//! ```text
//! shell.rs ──NBSend(fs (slot 7))──► fs_qemu (tệp này) ──► vifast_blksrv ──► virtio-blk (PCI/DMA)
//!         ◄──NBSend(ep::REPLY_U64)──                          └──► vifast_fs (journal + bitmap)
//! kernel: 0 dòng driver, 0 dòng FS; chỉ cấp cap (proc_fs_srv.rs) + chuyển lượt (proc_rt.rs)
//! ```
//!
//! # Hợp đồng phần cứng (`D2-275` Q5)
//!
//! * **Poll `used->idx`**, không IRQ/MSI; trần vòng [`v2/user/blksrv::SPIN_LIMIT`] ⇒ thiết bị
//!   treo trả `Timeout`, không treo tiến trình.
//! * **`KT-456`** (`D2-321`) — **bảo vệ DMA thật**: kế hoạch `with_ios(SLOT_IOSPACE)` +
//!   `with_iova(DMA_IOVA)` ⇒ U-mode **tự** `Retype(IOSpace)` → `IOSpace.Attach(bdf blk)` →
//!   `Frame.MapIo(arena DMA, iova ≠ pa)` rồi ca âm canary + đối chứng dương (xem
//!   [`vifast_blksrv::IommuProof`]) — in `# iommu:` với `distinct=1 canary_intact=1 positive=1`.
//!   Vắng `virtio-iommu` (`NotSupported 18`) ⇒ **`IOVA = PA`** như trước (`Frame.GetAddress`,
//!   `D2-275` Q5 #2): ảnh Mission `product-all` giữ nguyên byte/hành vi.
//! * **`flush_ok()` TRƯỚC `mount`** — cảnh báo của `KT-422b`: `vifast-fs` gọi `dev.flush()` trong
//!   **mỗi** `commit()`; thiếu `VIRTIO_BLK_F_FLUSH` thì mọi write/mkdir/unlink đỏ `Unsupported`
//!   ⇒ `FsError::Io`. Ở đây kiểm **trước** khi format/mount và thoát mã 3 nếu thiếu.
//! * **Fail-closed**: mọi chặng hỏng in `# fs: … err=<tên>` rồi `Exit(mã)`; không PANIC, không
//!   `unwrap`, không `unsafe`.
//!
//! # Bằng chứng (in từ dữ liệu đo, `D2-102`; ảnh sản phẩm không có TAP — `D2-08`)
//!
//! ```text
//! # blk: bdf=0:6.0 vendor=0x1af4 device=0x1001 class=0x010000
//! # blk: bar=4 base=0x30000000 size=16384 va=0x50000000 iova=pa
//! # blk: cap=16 q=8 ver1=1 flush=1 dma_pa=0x82c00000
//! # fs: medium=virtio-blk sectors=8192 formatted=1 used=6 total=8162
//! # fs: mount ok replay=0 ops=… served=…
//! # exec: path=/hello.elf src=fs bytes=516 entry=0x… ok=1
//! # persist: phase=… boot=… found=… size=… content_match=1
//! ```
//!
//! # Bố cục CSpace do `proc_fs_srv::build` dựng (`BootCapLayout` v3, `boot_abi = 3`)
//!
//! | ô | cap |
//! |---:|---|
//! | 7 | `Endpoint` request FS (**copy** của `fs` (slot 7) trong cnode gốc — shell gửi vào) |
//! | 4 | `Endpoint` reply (**copy** của `ep::REPLY_U64` — server trả về) |
//! | 10 | `Tcb` của chính fs_qemu |
//! | 20 | `CNode` self (cspace) |
//! | 30 | `SchedContext` |
//! | 35 | `VSpace` của chính fs_qemu (`MR0` của `Frame.Map`) |
//! | 36 | `Untyped` **RAM** 8 MiB căn 2 MiB (nguồn `Retype(Frame)` cho DMA) |
//! | 37 | `IrqControl` (không dùng: poll) |
//! | 38 | `Frame` 2 MiB của ECAM |
//! | 39 | `Untyped` **Device** (leaf BAR của `virtio-blk`) |
//! | 33 | `Reply` — reply cap của **người gọi `Call`** (`KT-447`, `Send(33)` trả lời) |
//!
//! # **`KT-447`** (`D2-314`) — `Call` chặn thật: reply cap + hai chế độ vòng phục vụ
//!
//! `KT-438` đo được: rig `proc_fs_srv` **không** cấp `Reply` cap ⇒ `fs_qemu` không thể `Recv`
//! kèm reply slot ⇒ kernel đánh `Cancelled` (15) cho người gọi `Call` và client đọc vùng nhận cũ
//! (`BadReply`). Nay rig cấp **một** object `Reply` ở ô [`FS_REPLY_SLOT`] (33) — cùng khuôn
//! `NS_REPLY_SLOT` (29) của `proc_namesrv` — nên vòng phục vụ có **hai** đường nhận:
//!
//! * **`Recv(FS, FS_REPLY_SLOT)`** (chặn): client `Call` ngủ trong kernel tới khi có reply;
//!   server trả lời bằng `Send(FS_REPLY_SLOT, …)`. Đường này **không** poll (`turns = 0`) và là
//!   mặc định của `u1b-std` từ `KT-447`.
//! * **`NBRecv` + `Yield`** (đường `KT-423h`, giữ nguyên): **chỉ** dùng khi ảnh có **thiết bị
//!   NVMe** và chưa mount xong (`# fs: nvme_present=1`) — lúc đó server phải còn lượt để poll
//!   `ns.vidl` chờ `nvmesrv` đăng ký `blk` (kernel **không** có `Recv` timeout, nên `Recv` chặn
//!   ở giai đoạn này sẽ không bao giờ chạy mount).
//!
//! Endpoint legacy `FS_REQ` (label `0x612` của shell) vẫn trả lời qua `ep::REPLY` (ô 4) —
//! `vishell`/`nvme` không đổi byte nào; bất biến: `FS_REQ` ⇔ `NBSend`, `fs.vidl` ⇔ `Call`.
#![no_std]
#![no_main]
// **Không** `forbid(unsafe_code)` Ở TỆP CHƯƠNG TRÌNH: `#[no_mangle]` cho `_start` là thuộc tính
// `unsafe` trong edition 2021 (cùng lý do `netsrv_qemu.rs`/`pci_probe.rs`). Không có khối
// `unsafe`/`asm!` nào khác; logic nằm ở crate `vifast-blksrv`/`vifast-fs`
// (`#![forbid(unsafe_code)]`).


#[path = "../../kernel/vifast-plat-common/src/ns_layout.rs"]
mod ns_layout;
use ns_layout::ep;
extern crate alloc;
extern crate vifast_blksrv;
extern crate vifast_fs;
extern crate vifast_pcidrv;
extern crate vifast_rt;
extern crate vifast_user_abi;

use core::fmt::{self, Write};

use vifast_blksrv::{Blksrv, OpenPlan};
use vifast_fs::{BlockDev, Fs, FsError, INODE_DIR, INODE_FILE, INODE_SYMLINK, MAX_PATH};
use vifast_fssrv::disk::{
    BlkWire, DiskError, IpcBlk, SectorDevice, SectorDisk, WireError, SECTOR_BYTES,
};
use vifast_fssrv::ns::{NsClient, NsError, NsReply, NsWire, NsWireError, BLK_NAME};
use vifast_fssrv::{protect, wire, FsServer};
use vifast_idl::fs as fsw;
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::invoke::{
    Invoke, SysInvoke, GET_ADDRESS, MAP, MAP_DEVICE, MAP_READ, MAP_USER, MAP_WRITE,
};
use vifast_pcidrv::Ecam;
use vifast_rt::{entry, BumpAlloc};
use vifast_user_abi::mmio::MmioRegion;
use vifast_user_abi::static_slot::StaticSlot;
use vifast_user_abi::{
    info, info_caps, info_label, info_length, note_received, put, read_received_caps, recv,
    set_recv_window, set_send_caps, syscall7, yield_now, MAX_CAPS, SYS_CALL, SYS_NB_RECV,
    SYS_NB_SEND, SYS_RECV, SYS_SEND, SYS_YIELD,
};

/// `#[global_allocator]` — `vifast-rt` (`--cfg rt_alloc`); phần `unsafe` của `GlobalAlloc` nằm ở
/// shim (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này.
///
/// **`KT-429`** — arena 8 KiB này nằm trong `.bss` của ảnh (2 trang `MAX_MAPPINGS` của **toàn
/// máy**); ảnh `fs.vidl` thêm ~5 KiB `.text` nên đã **lấy lại** hai trang đó ở chỗ khác: stack
/// `procsrv` 8 → 3 trang (`proc_rt::load_procsrv`) — xem dòng đo `# product exec bundle:`.
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace do `proc_fs_srv.rs` dựng — bản sao hằng (U-mode không link crate kernel).
// ---------------------------------------------------------------------------------------------

/// Ô `VSpace` của chính fs_qemu (`BootCapLayout.self_vspace`).
const SELF_VSPACE: u16 = 35;
/// Ô `Untyped` RAM 8 MiB (`BootCapLayout.ram_untyped`).
const RAM_UNTYPED: u16 = 36;
/// Ô `IrqControl` (`BootCapLayout.irq_ctrl`).
const IRQ_CTRL: u16 = 37;
/// Ô `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
const PCI_ECAM: u16 = 38;
/// Ô `Untyped` Device leaf BAR (`BootCapLayout.pci_mmio`).
const PCI_MMIO: u16 = 39;


/// **`KT-423h`** — bốn ô **trống** nhận cap của message `ns.vidl` (ô 13..16). Vì sao không dùng
/// 11/12: `nvmesrv` gửi `register` kèm **một** cap `Endpoint`; kernel cài cap vào receive window
/// **theo thứ tự**, ô 7 (request FS) đang bận ⇒ phải là ô trống, **khác nhau**.
const SLOT_WINDOW_NVME0: u64 = 13;
const SLOT_WINDOW_NVME1: u64 = 14;
const SLOT_WINDOW_NVME2: u64 = 15;
const SLOT_WINDOW_NVME3: u64 = 16;

/// **`KT-447`** (`D2-314`) — ô `Reply` **riêng** của fs_qemu (`proc_fs_srv::FS_REPLY_SLOT` = 33):
/// kernel cài reply cap của **người gọi `Call`** vào đây ở mỗi lượt `Recv(FS, FS_REPLY_SLOT)`, và
/// server trả lời bằng `Send(FS_REPLY_SLOT, …)` — đường `Call` chặn **không** poll (`turns = 0`).
///
/// Ô này **không** phải receive window (`13..16`), **không** phải `40`/`41` (Frame BAR/DMA của
/// driver), `45` (Frame IPC buffer), `44` (`SLOT_BLK_CAP`), `43` (Frame chia sẻ), `46/47`
/// (`ep::BLK_REQ`/`ep::BLK_REPLY`). **Bài học đo được**: `41` là `SLOT_DMA_FRAME` — đặt `Reply`
/// ở đó thì `Retype(Frame)` của driver gặp ô bận: ảnh in `# fs: no device … err=Driver` (lượt
/// chẩn đoán mở thêm `Debug` cho ra `dbg=Driver(NotSupported)`), **0** dòng `# blk:`.
const FS_REPLY_SLOT: u64 = 33;

// ---------------------------------------------------------------------------------------------
// **`KT-429`** (`D2-286`) — server `fs.vidl` của `fs_qemu`: nhận **buffer cap** của client
// (`Frame` 4 KiB), `Frame.Map` vào VSpace của **chính server** rồi `read`/`write` trên đó.
//
// Ô nhận cap = **window[0]** (`SLOT_WINDOW_NVME0` = 13): kernel cài cap nhận vào receive window
// **theo thứ tự cap trong message**, mỗi request `fs.vidl` mang **đúng một** cap ⇒ luôn vào ô 0.
// Sau mỗi request server **dọn** ô đó (`CNode.Delete`) — kernel **bỏ qua** cap khi ô đích đang
// bận (`plan_cap_transfer`: `occupied[i] ⇒ skipped`), nên không dọn thì request thứ hai mất cap
// **im lặng** (đo được: `read`/`write` lần 2 trả `InvalidArgument`).
// ---------------------------------------------------------------------------------------------

/// Ô `CNode` self của fs_qemu (`proc_fs_srv::SLOT_CSPACE` = 20) — đích của `CNode.Delete`.
const SLOT_CSPACE: u64 = 20;
/// VA (root index 1) map **buffer của client** — ngoài segment/stack/IPC buffer (`0x4000_…`),
/// ECAM (`0x5000_0000`), BAR (`0x6000_0000`), DMA (`0x6020_0000`), Frame chia sẻ (`0x6050_0000`).
const CLIENT_BUF_VA: u64 = 0x6060_0000;
/// Cỡ buffer `fs.vidl`: **một trang 4 KiB** (client gửi cap `Frame` 4 KiB; `MAX_IO` = 512 B của
/// client nằm trong một trang).
const CLIENT_BUF_BYTES: usize = 4096;
/// Trần **staging** cho buffer `fs.vidl`: bằng trần I/O của client (`fs::MAX_IO = 512` — `KT-428`
/// hạ trần vì stack ảnh `exec` chỉ 1 trang). Vùng đệm này nằm trên **stack** `rt_main`, mà ảnh
/// `fs_qemu` chỉ có 4 trang stack ⇒ **không** giữ 4 KiB ở đây. Request dài hơn ⇒ `InvalidArgument`
/// của `wire::handle` (fail-closed, không tràn stack).
const CLIENT_STAGE_BYTES: usize = 512;
/// Cờ `Frame.Map` cho buffer RAM: `R | W | U` (không `X`, không `DEVICE`).
const CLIENT_BUF_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER;
/// `Frame.Map`/`Frame.Unmap` = method 0/1 của object `Frame` (`spec/abi.toml`).
const FRAME_MAP_METHOD: u32 = 0;
const FRAME_UNMAP_METHOD: u32 = 1;
/// `CNode.Delete` = method 4 của object `CNode` (`spec/abi.toml`).
const CNODE_DELETE_METHOD: u32 = 4;
/// Nhãn `fs.vidl` là **id method 0..=10** (`spec/protocols/fs.vidl`, stub `vifast_idl::fs`:
/// 10 method cũ + `generation` append-only của `KT-843`): dải này **không** chồng nhãn legacy
/// (`FS_REQ` = 0x612) hay dải nội bộ ảnh (`0x7_F0x`).
const FS_VIDL_MAX_LABEL: u32 = 10;

/// `KError::Busy` (14) — `NB_Recv` trên hàng rỗng; **không** phải lỗi (chỉ `Yield` rồi thử lại).
const NB_RECV_BUSY: u64 = 14;

/// Ô nháp `Retype(Frame, 21)` cho BAR và `Retype(Frame, 12)` cho DMA.
const SLOT_BAR_FRAME: u64 = 40;
const SLOT_DMA_FRAME: u64 = 41;
/// **`KT-456`** (`D2-321` Đợt 3a) — ô CPTR **trống** (không cap nào khác dùng trong cnode fs:
/// `4/7/10/11/12/13..16/20/30/33/35..39/40/41/43/44/45/46/47`) để U-mode tự `Retype(IOSpace)`
/// vào — chính cap `IOSpace` này được `Attach` BDF `virtio-blk` rồi `Frame.MapIo` arena DMA.
const SLOT_IOSPACE: u64 = 42;
/// **`KT-456`** — IOVA map arena DMA khi ảnh có `virtio-iommu` thật. **Khác PA** (RAM QEMU bắt
/// đầu `0x8000_0000`): DMA đi qua bảng IOVA của `virtio-iommu`, không phải trùng PA.
const DMA_IOVA: u64 = 0x2000_0000;

/// **`KT-474b`** (Đợt 3b `D2-323`) — ô cap `Notification` **do rig** `proc_fs_srv` cấp
/// (`FS_NTFN_SLOT`): kênh **duy nhất** `IrqHandler` báo ngắt `virtio-blk` tới driver. Ca âm
/// `blk-no-irq` **không** cấp ⇒ `SetNotification` trả `SlotEmpty 8` (fail-closed, rơi về poll).
#[allow(dead_code)]
const NTFN_SLOT: u64 = 48;
/// Byte `Interrupt Pin` của config space PCI (PCI Local Bus 3.0 §6.2.2): `1..=4` = INTx A..D.
#[allow(dead_code)]
const CFG_INTERRUPT_PIN: u8 = 0x3D;
/// Trần số ngắt xử lý trước khi bỏ (thiết bị bắn liên tục **không** giữ tiến trình vô hạn).
const IRQ_MAX: u32 = 4096;

/// **`KT-474b`** — **nguồn chờ** của một request `virtio-blk` khi ảnh có **ngắt thật**: cài
/// [`vifast_blksrv::IrqWait`] bằng `Notification.Wait` (`recv(NTFN_SLOT)`).
///
/// `wakes` > 0 ⇔ driver **thật sự** được đánh thức bởi ngắt; `timeouts` > 0 ⇔ kernel đã gửi
/// **deadline timer notification** (`badge = 0`) khi hết cửa sổ mà mất ngắt — driver khi đó rơi về
/// poll có trần (không treo).
/// **`KT-474b`** — bộ đếm **đo được** của đường ngắt khối (in ở dòng `# blk: irq_wakes=…`):
/// `WAKE` = số lần `Notification.Wait` thức dậy bởi **ngắt thật** (`badge != 0`); `TIMEOUTS` = số
/// lần kernel gửi **deadline timer notification** (`badge = 0`); `ACKS` = số `Ack` (unmask);
/// `ISR_HITS` = số lần đọc `ISR` thấy bit nguồn (thiết bị báo thật).
#[allow(dead_code)]
static WAKE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[allow(dead_code)]
static TIMEOUTS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[allow(dead_code)]
static ACKS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[allow(dead_code)]
static ISR_HITS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// **`KT-474b`** — mã lỗi **đầu tiên** của `IrqHandler.Ack` (0 = chưa lỗi lần nào). Có mặt để ca
/// hỏng in được **mã ABI** thay vì "ack=0" câm.
#[allow(dead_code)]
static ACK_ERR: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);


#[allow(dead_code)] // ảnh không `--cfg blk_irq` không dùng (Mission giữ đường poll)
struct BlkWake {
    /// **`KT-474b`** — tay nắm invocation (`Ack` = unmask line sau khi đã đọc ISR).
    inv: SysInvoke,
    /// Ô cap `IrqHandler` do `GetLine` cấp (`Ack`/`Clear` gọi trên nó).
    handler: u64,
}

#[allow(dead_code)] // xem `BlkWake`
impl vifast_blksrv::IrqWait for BlkWake {
    fn wait(&mut self) {
        // `Notification.Wait` thật: TCB chặn (`BlockedOnNotification`) tới khi kernel
        // `irq_deliver` → `notification_signal`; payload `(word, badge)` do core giao.
        let r = recv(NTFN_SLOT, REPLY_NONE);
        if r[0] != 0 || r[4] == 0 {
            // `badge = 0` **không thể** là ngắt thật (`irq_deliver` giao `1 << line`, line ≥ 1):
            // đây là **deadline timer notification** của kernel (`proc_irq::deadline_signal`) —
            // driver rơi về poll có trần thay vì treo.
            TIMEOUTS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            return;
        }
        WAKE.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
}

/// **`KT-474b`** — bind line ngắt của `virtio-blk`: đọc `Interrupt Pin` từ config space thật,
/// đổi sang line PLIC theo `interrupt-map` của QEMU `virt` ([`vifast_blksrv::intx_line`]), rồi
/// `IrqControl.GetLine` + `IrqHandler.SetNotification` ([`NTFN_SLOT`]).
///
/// Kernel bật line ở PLIC **trong cùng invocation** `SetNotification` (`KT-419-fix`) — bind
/// **không** tự bật nguồn dữ liệu. Lỗi **có tên** từng bước: ca âm "không bind được ⇒ không bật
/// line, không nuốt ngắt, vẫn đọc được bằng poll".
#[allow(dead_code)] // xem `BlkWake`
fn bind_blk_irq(
    inv: &mut SysInvoke,
    dev: u8,
    pin: u8,
) -> Result<(u16, u8, u64), (&'static str, u64)> {
    use vifast_abi::{IRQCONTROL_GETLINE, IRQHANDLER_SETNOTIFICATION};
    let Some(line) = vifast_blksrv::intx_line(dev, pin) else {
        return Err(("interrupt_pin", u64::from(pin)));
    };
    let handler = match inv.invoke(
        u64::from(IRQ_CTRL),
        IRQCONTROL_GETLINE,
        [u64::from(line), 0, 0, 0],
    ) {
        Ok((_, slot)) => slot,
        Err(code) => return Err(("get_line", code)),
    };
    match inv.invoke(handler, IRQHANDLER_SETNOTIFICATION, [NTFN_SLOT, 0, 0, 0]) {
        Ok(_) => Ok((line, pin, handler)),
        Err(code) => Err(("set_notification", code)),
    }
}

#[allow(dead_code)] // xem `BlkWake`
impl BlkWake {
    /// **`KT-474b`** — kết thúc một thao tác: đọc (xoá) `ISR` của thiết bị **rồi** `Ack` (unmask).
    ///
    /// Thứ tự **bắt buộc** với PLIC level-triggered: `Ack` trước khi đọc ISR ⇒ nguồn INTx còn mức
    /// cao ⇒ PLIC báo lại ngay (bão ngắt) — đúng bài học `KT-474` của `virtio-input`.
    fn finish(&mut self, dev: &mut Blksrv) {
        if dev.read_isr() != 0 {
            ISR_HITS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
        match self.inv.invoke(self.handler, vifast_abi::IRQHANDLER_ACK, [0; 4]) {
            Ok(_) => {
                ACKS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            }
            Err(code) => {
                if ACK_ERR.load(core::sync::atomic::Ordering::Relaxed) == 0 {
                    ACK_ERR.store(code as u32, core::sync::atomic::Ordering::Relaxed);
                }
            }
        }
    }
}

/// VA (root index 1 của Sv39) **ngoài** mọi segment/stack/IPC buffer của loader.
const ECAM_VA: u64 = 0x5000_0000;
/// VA căn 2 MiB của BAR (một Frame Device 2 MiB).
const BAR_VA: u64 = 0x6000_0000;
/// VA căn 4 KiB của arena DMA (một Frame RAM 4 KiB).
const DMA_VA: u64 = 0x6020_0000;
/// Cờ `Frame.Map` cho ECAM: `R | W | U | DEVICE` (**không** `X`).
const ECAM_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE;
/// Cỡ ECAM: **2 MiB** = `add_boot_frame(ECAM_BASE, 21)` (`proc_fs_srv.rs`).
const ECAM_BYTES: usize = 2 << 20;

/// Mã thoát khi hỏng phần kernel/cap (khác 0 để runner thấy ngay). **Thiếu thiết bị đĩa** là
/// đường bình thường của ảnh không có `-drive` ⇒ in `# fs: no device` rồi `Exit(0)` (boot tiếp).
const EXIT_GETADDRESS: u64 = 90;
const EXIT_MAP: u64 = 91;
const EXIT_MMIO: u64 = 92;
const EXIT_DRIVER: u64 = 93;
const EXIT_FLUSH: u64 = 94;
const EXIT_FORMAT: u64 = 95;
const EXIT_MOUNT: u64 = 96;

/// Trần lượt phục vụ của vòng `NBRecv → handle → NBSend` (bounded — không treo ảnh khi shell
/// thoát; kernel cũng ngừng chuyển lượt khi shell `Exit`). Mỗi lượt = một `Yield`.
/// Hạn gửi reply (`NBSend` + `Yield`) trước khi bỏ — shell luôn vào `recv(ep::REPLY_U64)` sau khi gửi.
const REPLY_BUDGET: u64 = 200_000;

/// `a1` của `Recv`/`NBSendRecv` khi **không** có cap Reply (`syscall::REPLY_NONE`, `spec` ABI).
const REPLY_NONE: u64 = u64::MAX;

// ---------------------------------------------------------------------------------------------
// **`KT-423h`/`KT-425`** — `fssrv` trên đĩa **NVMe**: `blk.vidl` qua Endpoint tới `nvmesrv`.
//
// Ô cap do rig `proc_nvme::publish` cấp lúc boot (`fs_qemu` và ảnh `run /nvmesrv.elf` cùng thấy):
// 43 Frame 4 KiB dùng chung (dữ liệu sector), 46/47 Endpoint request/reply `blk.vidl`. Tên `blk`
// tra qua **`namesrv` thật** (`ns.lookup` trên `NS_EP` ô 28, `KT-425`); reply cap cài cap
// `Endpoint` vào receive window của fs rồi `D2-290` cho phép **giữ** `RIGHT_GRANT` ⇒ `fs_qemu`
// **chuyển ngay** cap đã nhận từ window[0] sang ô riêng [`SLOT_BLK_CAP`] (44) và `IpcWire` gửi
// request lên **chính cap đã tra** (không đoán ô 46). Chỉ khi namesrv xác nhận tên **không**
// kèm cap mới fallback cap rig của ảnh (in lý do có tên). Không còn kênh 48 tự chế / `NameTable`
// trong ảnh. Số ô **không** nới.
// ---------------------------------------------------------------------------------------------

/// Ô `Frame` 4 KiB dùng chung (`proc_nvme::SHARED_FRAME_SLOT`).
const SHARED_SLOT: u64 = 43;
/// Ô **riêng** giữ cap `Endpoint` `blk.vidl` do `ns.lookup` trả (`D2-290`). Vì sao phải chuyển
/// khỏi window: reply cap của `lookup` luôn vào **window[0]** (`SLOT_WINDOW_NVME0` = 13), mà ô
/// đó còn là đích buffer cap của `fs.vidl` (`KT-429`) — giữ nguyên thì request `fs.vidl` đầu
/// tiên bị kernel bỏ cap **mềm** (ô đích bận) và client mất buffer.
const SLOT_BLK_CAP: u64 = 44;
/// `CNode.Move` = method 2 của object `CNode` (`spec/abi.toml`).
const CNODE_MOVE_METHOD: u32 = 2;
/// VA map Frame 4 KiB dùng chung (ngoài segment/stack/IPC buffer/BAR/DMA).
const SHARED_VA: u64 = 0x6050_0000;
/// Cỡ Frame dùng chung (một sector 512 B + dư).
const SHARED_BYTES: usize = 4096;
/// Cờ map Frame **RAM**: `R | W | U` (không `DEVICE`).
const RAM_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER;
/// Nhãn nội bộ **kết thúc**: `fssrv` bảo `nvmesrv` in tổng kết + `Exit(0)` (không phải method của
/// `blk.vidl` — dải label nội bộ ảnh, ngoài 0..4).
const BLK_DONE_LABEL: u32 = 0x7_F01;
/// Trần vòng chờ reply `blk.vidl` (mỗi vòng một `Yield` — không treo server).
const BLK_REPLYLY_BUDGET: u64 = 400_000;

// Giao thức FS của shell (bản sao **hằng** từ `proc_abi.rs` cũ — `fs` (slot 7) đã rời bảng legacy ở
// `KT-422c`: endpoint giờ thuộc rig U-mode `proc_fs_srv.rs`, không còn trong `SVC_NAMES`).
const FS_REQ: u64 = 0x612;
const FS_REPLY: u64 = 0x613;
const OP_PATH: u64 = 0x10;
const OP_LS: u64 = 0x11;
const OP_CAT: u64 = 0x12;
const OP_WRITE: u64 = 0x13;
const OP_TRUNC: u64 = 0x14;
const OP_STAT: u64 = 0x15;
const OP_SYNC: u64 = 0x16;
const OP_MKDIR: u64 = 0x17;
const OP_RM: u64 = 0x18;
const OP_MV: u64 = 0x19;
const OP_LN: u64 = 0x1a;
const OP_FSCK: u64 = 0x1b;
const OP_PATH2: u64 = 0x1c;
const OP_STATFS: u64 = 0x1d;
const ST_OK: u64 = 0;
const ST_END: u64 = 1;
const ST_ERR: u64 = 2;
const ST_NOFS: u64 = 3;
/// Số byte chở được trong 3 MR word.
const REPLY_BYTES: usize = 24;
/// `uid` của server (toàn quyền trong `can_read`/`can_write`; `fs.vidl` không mang uid —
/// `KT-422b` ghi rõ, ánh xạ badge→uid thuộc `KT-424`).
const SERVER_UID: u16 = 0;

// ---------------------------------------------------------------------------------------------
// In một dòng bằng **một** syscall `DebugPutStr`
// ---------------------------------------------------------------------------------------------

/// Đệm một dòng ≤ 192 B. Mỗi dòng đi qua **đúng một** `put` (cùng khuôn `netsrv_qemu.rs`).
struct Line {
    buf: [u8; 192],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 192],
            len: 0,
        }
    }

    fn flush(&self) {
        put(&self.buf[..self.len]);
    }
}

impl Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let room = self.buf.len() - self.len;
        let bytes = text.as_bytes();
        let take = room.min(bytes.len());
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        if take < bytes.len() {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

/// In một dòng evidence `# blk:`/`# fs:` (không cấp phát).
macro_rules! ev_line {
    ($tag:expr, $($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# {}: ", $tag);
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}

fn yield_cpu() {
    let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
}

// ---------------------------------------------------------------------------------------------
// Adapter `SectorDevice` ↦ `Blksrv` (blk.vidl)
// ---------------------------------------------------------------------------------------------

/// `blk.vidl` trên [`Blksrv`]: đúng 4 thao tác của [`SectorDevice`] (`capacity/read/write/flush`).
struct BlkVol {
    dev: Blksrv,
    /// **`KT-474b`** — `Some` ⇔ đã bind ngắt `virtio-blk`: mỗi thao tác **chặn** trên
    /// `Notification` thay vì quay vòng `used->idx`, rồi đọc ISR + `Ack` (unmask). `None` ⇒
    /// **đường poll cũ** (`[SPIN_LIMIT]` vòng) — ca âm `blk-no-irq` và thiết bị không INTx.
    irq_wait: Option<BlkWake>,
}

impl SectorDevice for BlkVol {
    fn capacity_sectors(&self) -> u64 {
        self.dev.capacity_sectors()
    }

    fn read_sector(&mut self, lba: u32, out: &mut [u8; SECTOR_BYTES]) -> Result<(), DiskError> {
        match self.irq_wait.as_mut() {
            Some(irq_wait) => {
                let r = self.dev.read_sector_wait(irq_wait, lba, out);
                irq_wait.finish(&mut self.dev);
                r.map_err(|_| DiskError::Io)
            }
            None => self.dev.read_sector(lba, out).map_err(|_| DiskError::Io),
        }
    }

    fn write_sector(&mut self, lba: u32, data: &[u8; SECTOR_BYTES]) -> Result<(), DiskError> {
        match self.irq_wait.as_mut() {
            Some(irq_wait) => {
                let r = self.dev.write_sector_wait(irq_wait, lba, data);
                irq_wait.finish(&mut self.dev);
                r.map_err(|_| DiskError::Io)
            }
            None => self.dev.write_sector(lba, data).map_err(|_| DiskError::Io),
        }
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        match self.irq_wait.as_mut() {
            Some(irq_wait) => {
                let r = self.dev.flush_wait(irq_wait);
                irq_wait.finish(&mut self.dev);
                r.map_err(|_| DiskError::Io)
            }
            None => self.dev.flush().map_err(|_| DiskError::Io),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Giao thức FS của shell (bản sao `proc_fs::FsSvc` cũ — cùng bố cục MR, cùng mã lỗi)
// ---------------------------------------------------------------------------------------------

/// Ánh xạ `FsError` ⇒ mã lỗi ABI **cũ** mà shell in `code=` (một nguồn: `spec/abi.toml [error]`;
/// `proc_abi::ST_ERR` + byte 1). Không đổi số nào so với `proc_fs::err_code` đã gỡ.
const fn err_code(error: FsError) -> u64 {
    match error {
        FsError::Io => 1,
        FsError::Invalid => 2,
        FsError::NoSpace => 3,
        FsError::NoInode => 4,
        FsError::NotFound => 5,
        FsError::Exists => 6,
        FsError::NotDir => 7,
        FsError::IsDir => 8,
        FsError::NotEmpty => 9,
        FsError::NoAccess => 10,
        FsError::NameTooLong => 11,
        FsError::BadFd => 12,
        FsError::TooManyWrites => 13,
        FsError::Corrupt => 14,
    }
}

/// **`KT-422c`** — khe đĩa **gắn sau**: `Fs::empty` là `const fn` nên `Fs` dựng được lúc biên
/// dịch **chỉ khi** `dev` const; đĩa thật (`SectorDisk<BlkVol>`) chỉ có sau khi driver chạy.
/// `DiskSlot` giữ `Option` và `set()` ở đường init — nhờ vậy `Fs` **một bản duy nhất** nằm ở
/// `.bss` ([`FS`]), không bao giờ copy 13,4 KiB qua stack.
/// **`KT-423h`** — phương tiện của ảnh: `virtio-blk` (mặc định) hoặc **NVMe qua `blk.vidl`**
/// (`nvmesrv`). Enum để `Fs` chỉ có **một** bản generic (`Fs<DiskSlot>`) — mount lại trên NVMe
/// không sinh bản `Fs` thứ hai (tiết kiệm ~15 KiB text + 13 KiB `.data` mapping, `KT-423h`).
enum DiskVol {
    Virtio(SectorDisk<BlkVol>),
    Nvme(SectorDisk<IpcBlk<IpcWire>>),
}

impl DiskVol {
    fn read(&mut self, lba: u32, out: &mut [u8; vifast_fs::BLOCK_SIZE]) -> Result<(), FsError> {
        match self {
            DiskVol::Virtio(disk) => disk.read(lba, out),
            DiskVol::Nvme(disk) => disk.read(lba, out),
        }
    }

    fn write(&mut self, lba: u32, data: &[u8; vifast_fs::BLOCK_SIZE]) -> Result<(), FsError> {
        match self {
            DiskVol::Virtio(disk) => disk.write(lba, data),
            DiskVol::Nvme(disk) => disk.write(lba, data),
        }
    }

    fn block_count(&self) -> u32 {
        match self {
            DiskVol::Virtio(disk) => disk.block_count(),
            DiskVol::Nvme(disk) => disk.block_count(),
        }
    }

    fn flush(&mut self) -> Result<(), FsError> {
        match self {
            DiskVol::Virtio(disk) => disk.flush(),
            DiskVol::Nvme(disk) => disk.flush(),
        }
    }
}

struct DiskSlot(Option<DiskVol>);

impl DiskSlot {
    const fn empty() -> Self {
        Self(None)
    }

    fn set(&mut self, disk: SectorDisk<BlkVol>) {
        self.0 = Some(DiskVol::Virtio(disk));
    }

    /// **`KT-423h`** — gắn volume NVMe (sau khi đã `fs.clear()`; `initialize()` mount lại).
    fn set_nvme(&mut self, disk: SectorDisk<IpcBlk<IpcWire>>) {
        self.0 = Some(DiskVol::Nvme(disk));
    }

    fn disk(&mut self) -> Result<&mut DiskVol, FsError> {
        self.0.as_mut().ok_or(FsError::Io)
    }
}

impl BlockDev for DiskSlot {
    fn read(&mut self, lba: u32, out: &mut [u8; vifast_fs::BLOCK_SIZE]) -> Result<(), FsError> {
        self.disk()?.read(lba, out)
    }

    fn write(&mut self, lba: u32, data: &[u8; vifast_fs::BLOCK_SIZE]) -> Result<(), FsError> {
        self.disk()?.write(lba, data)
    }

    fn block_count(&self) -> u32 {
        self.0.as_ref().map_or(0, DiskVol::block_count)
    }

    fn flush(&mut self) -> Result<(), FsError> {
        self.disk()?.flush()
    }
}

/// **Một** bản `Fs` của tiến trình — `.bss`, `const` init, `initialize()` tại chỗ.
///
/// **`KT-429`** — bọc trong [`FsServer`] (`fssrv`): cùng **một** volume phục vụ **hai** giao
/// thức — `OP_*` legacy của shell (qua [`FsServer::fs_mut`], đúng `Svc` cũ **0 đổi**) và
/// `fs.vidl` 10 method (`wire::handle` + bảng fd tĩnh của `fssrv`). `from_parts` là `const fn`
/// nên `Fs` vẫn **một bản** ở `.bss` (không copy 13,4 KiB qua stack); đĩa gắn **tại chỗ** bằng
/// `FsServer::attach` (`dev_mut().set` + `initialize`) đúng khuôn `KT-422c`.
static FS: StaticSlot<FsServer<DiskSlot>> =
    StaticSlot::new(FsServer::from_parts(Fs::empty(DiskSlot::empty())));
/// Biên **duy nhất** giữa `fssrv` (`IpcBlk`) và IPC thật của ảnh: `NBSend` request trên ô 46,
/// `NBRecv` reply trên ô 47, dữ liệu sector trong Frame 4 KiB dùng chung tại [`SHARED_VA`].
struct IpcWire {
    /// CPTR cap `Endpoint` của `blk` **do `ns.lookup` trả** (reply cap cài vào receive window
    /// của fs) — dùng đúng cap đã tra, không đoán ô 46.
    blk: u64,
}

impl IpcWire {
    fn region() -> Result<MmioRegion, WireError> {
        MmioRegion::new(SHARED_VA as usize, SHARED_BYTES)
            .map_err(|_| WireError::Transport(EXIT_MMIO as u32))
    }

    /// Chép `data` (≤ 4 KiB) vào Frame dùng chung — từng `u64` little-endian.
    fn stage_shared(data: &[u8]) -> Result<(), WireError> {
        if data.len() > SHARED_BYTES {
            return Err(WireError::BadReply);
        }
        let shared = Self::region()?;
        let mut index = 0usize;
        while index + 8 <= data.len() {
            let mut word = [0u8; 8];
            word.copy_from_slice(&data[index..index + 8]);
            let _ = shared.write_u64(index, u64::from_le_bytes(word));
            index += 8;
        }
        let rest = data.len() - index;
        if rest > 0 {
            let mut word = [0u8; 8];
            word[..rest].copy_from_slice(&data[index..]);
            let _ = shared.write_u64(index, u64::from_le_bytes(word));
        }
        Ok(())
    }

    /// Lấy `out` (≤ 4 KiB) từ Frame dùng chung.
    fn fetch_shared(out: &mut [u8]) -> Result<(), WireError> {
        if out.len() > SHARED_BYTES {
            return Err(WireError::BadReply);
        }
        let shared = Self::region()?;
        let mut index = 0usize;
        while index + 8 <= out.len() {
            let word = shared.read_u64(index).map_err(|_| WireError::BadReply)?;
            out[index..index + 8].copy_from_slice(&word.to_le_bytes());
            index += 8;
        }
        let rest = out.len() - index;
        if rest > 0 {
            let word = shared.read_u64(index).map_err(|_| WireError::BadReply)?;
            out[index..].copy_from_slice(&word.to_le_bytes()[..rest]);
        }
        Ok(())
    }
}

impl BlkWire for IpcWire {
    fn stage(&mut self, data: &[u8]) -> Result<(), WireError> {
        Self::stage_shared(data)
    }

    fn fetch(&mut self, data: &mut [u8]) -> Result<(), WireError> {
        Self::fetch_shared(data)
    }

    fn roundtrip(&mut self, label: u32, sector: u64, count: u32) -> Result<u64, WireError> {
        // `length` = **arity của method** (`blk.vidl`): `capacity`/`sector_size`/`flush` = 0 MR,
        // `read`/`write` = 2 MR. Gửi sai arity ⇒ `nvmesrv` trả `ERR|5<<8` (decode fail-closed) —
        // đo được `BadReply` khi gửi `capacity` với `length=2`.
        let arity = vifast_idl::blk::arity(label).unwrap_or(2);
        let raw = info(label, 0, false, arity);
        let sent = syscall7(
            SYS_NB_SEND,
            self.blk,
            raw,
            sector,
            u64::from(count),
            0,
            0,
        );
        if sent[0] != 0 {
            return Err(WireError::Transport(sent[0] as u32));
        }
        let mut budget = BLK_REPLYLY_BUDGET;
        while budget > 0 {
            let r = syscall7(SYS_NB_RECV, ep::BLK_REPLYLY_U64, 0, 0, 0, 0, 0);
            if r[0] == 0 {
                let reply_label = info_label(r[2]);
                let length = info_length(r[2]);
                if reply_label == label | vifast_idl::blk::REPLY_BIT && length == 1 {
                    return Ok(r[3]);
                }
                return Err(WireError::BadReply);
            }
            if r[0] != NB_RECV_BUSY {
                return Err(WireError::Transport(r[0] as u32));
            }
            budget -= 1;
            yield_cpu();
        }
        Err(WireError::Timeout)
    }
}

/// **`KT-425`** — transport thật của `ns.vidl`: `Call(NS_EP)` chặn tới reply, cap `Reply` do
/// kernel cài cho **namesrv** (tiến trình U-mode độc lập). `NS_EP` là hằng bố cục boot
/// (`vifast_fssrv::ns::NS_EP` — bản sao U-mode, checker đối chiếu `proc_abi.rs`).
struct IpcNs;

impl NsWire for IpcNs {
    fn call(
        &mut self,
        raw_info: u64,
        mr: [u64; 4],
        cap: Option<u64>,
    ) -> Result<NsReply, NsWireError> {
        match cap {
            Some(slot) => {
                set_send_caps(&[slot]);
            }
            None => {
                set_send_caps(&[]);
            }
        }
        let r = syscall7(
            SYS_CALL,
            u64::from(vifast_fssrv::ns::NS_EP),
            raw_info,
            mr[0],
            mr[1],
            mr[2],
            mr[3],
        );
        if r[0] != 0 {
            // `InvalidCapability` (1) = `NS_EP` vắng ⇒ namesrv **không có** — fail-closed có tên.
            return Err(if r[0] == 1 {
                NsWireError::NoService
            } else {
                NsWireError::Transport(r[0] as u32)
            });
        }
        note_received(r[2]);
        let caps = read_received_caps();
        let reply_cap = if caps.count > 0 {
            Some(caps.slots[0])
        } else {
            None
        };
        Ok(NsReply {
            label: info_label(r[2]),
            length: info_length(r[2]),
            mr: [r[3], r[4], r[5], r[6]],
            cap: reply_cap,
        })
    }
}

/// Tra tên `blk` với **namesrv thật**: `Ok(cptr)` ⇔ tên đã đăng ký (cap reply nếu kernel cài
/// được); `Err(Missing)` ⇔ namesrv sống nhưng `blk` chưa đăng ký (chờ `nvmesrv`); lỗi khác ⇒
/// fail-closed **có tên** (không mount nửa đường).
///
/// **`D2-290`** — cap chuyển qua IPC **giữ đúng quyền cap nguồn** (kể cả `RIGHT_GRANT`), nên
/// namesrv U-mode **chuyển tiếp được** cap `Endpoint` dịch vụ trong reply `ns.lookup`: kernel
/// cài cap thật vào window[0] của fs. Hàm **chuyển ngay** cap đó sang ô riêng [`SLOT_BLK_CAP`]
/// (`CNode.Move`) để chừa window[0] cho buffer cap `fs.vidl` (`KT-429`), rồi dùng **chính cap
/// đã tra** — không đoán ô.
///
/// Chỉ fallback cap **rig** `proc_nvme::publish` (ô [`ep::BLK_REQ_U64`], cùng object `Endpoint`
/// với cap `nvmesrv` đăng ký) khi `namesrv` xác nhận tên **mà** reply **không** kèm cap
/// (`lookup_cap` = `Ok(None)`) — in dòng `# fs: ns lookup cap=none fallback=rig`, không im lặng.
fn lookup_blk() -> Result<u64, NsError> {
    match NsClient::new(IpcNs).lookup_cap(BLK_NAME)? {
        Some(cptr) => {
            if let Some(slot) = move_blk_cap(cptr) {
                ev_line!("fs", "ns lookup name=blk ep={} cap=ok", slot);
                return Ok(slot);
            }
            // `CNode.Move` bị từ chối (ô đích bận — bố cục rig không xảy ra): vẫn dùng **đúng
            // cap vừa nhận** ở window[0], không đoán ô; in lý do có tên.
            ev_line!(
                "fs",
                "ns lookup name=blk ep={} cap=ok move=0 (dung cap window)",
                cptr
            );
            Ok(cptr)
        }
        None => {
            ev_line!("fs", "ns lookup cap=none fallback=rig");
            Ok(u64::from(ep::BLK_REQ_U64))
        }
    }
}

/// `CNode.Move(src, dst)` trên cspace của fs — chuyển cap nhận từ reply `ns.lookup` khỏi
/// window[0] sang ô riêng. Trả `Some(dst)` ⇔ kernel nhận; `None` ⇒ giữ nguyên nguồn.
fn move_blk_cap(src: u64) -> Option<u64> {
    let moved = syscall7(
        SYS_CALL,
        SLOT_CSPACE,
        info(CNODE_MOVE_METHOD, 0, false, 2),
        src,
        SLOT_BLK_CAP,
        0,
        0,
    );
    if moved[0] == 0 {
        Some(SLOT_BLK_CAP)
    } else {
        None
    }
}

/// Mount volume NVMe **qua `blk.vidl`** rồi tự kiểm đọc/ghi tệp runner seed.
///
/// Trả `true` ⇔ mount + đọc `/nvme.txt` khớp + ghi `/nvme-out.txt` + `fsync` thành công; lỗi in
/// **một** dòng `# fs: nvme err=…` có tên rồi `false` (fail-closed, không mount nửa vời).
fn nvme_mount_and_verify(inv: &mut SysInvoke, blk_cap: u64) -> bool {
    ev_line!("fs", "ns lookup name=blk ep={} ok=1", blk_cap);
    if let Err(code) = inv.invoke(
        SHARED_SLOT,
        MAP,
        [u64::from(SELF_VSPACE), SHARED_VA, RAM_FLAGS, 0],
    ) {
        ev_line!("fs", "nvme shared_map err={}", code);
        return false;
    }
    let ipc = match IpcBlk::negotiate(IpcWire { blk: blk_cap }) {
        Ok(ipc) => ipc,
        Err(error) => {
            ev_line!("fs", "nvme connect err={}", error.name());
            return false;
        }
    };
    let sectors = ipc.capacity_sectors();
    let mut disk = SectorDisk::new(ipc);
    let mut probe = [0u8; vifast_fs::BLOCK_SIZE];
    let formatted = match vifast_fs::BlockDev::read(&mut disk, 1, &mut probe) {
        Ok(()) => &probe[..4] == b"VF04",
        Err(_) => false,
    };
    if !formatted {
        ev_line!("fs", "nvme err=unformatted");
        return false;
    }
    // Dùng lại **một** `Fs` (generic `DiskSlot`): mount lại trên NVMe — shell đã được thay bằng
    // `nvmesrv` nên không còn request FS trên volume cũ; `SectorDisk` không cache nên `initialize`
    // reset sạch trạng thái (inode/bitmap/journal) tại chỗ.
    let fs = FS.get_mut().fs_mut();
    fs.dev_mut().set_nvme(disk);
    if let Err(error) = fs.initialize() {
        ev_line!("fs", "nvme mount err={:?}", error);
        return false;
    }
    let (used, total) = fs.usage();
    ev_line!(
        "fs",
        "mount ok medium=nvme sectors={} formatted=1 used={} total={}",
        sectors,
        used,
        total
    );
    // Đọc tệp runner seed bằng `vifast-fsutil put-file` — so **từng byte** với mẫu.
    let mut buf = [0u8; 32];
    let read = match fs.lookup(b"/nvme.txt", SERVER_UID) {
        Ok(ino) => fs.read(ino, 0, &mut buf, SERVER_UID).unwrap_or(0),
        Err(_) => 0,
    };
    let expect = b"vifast-nvme-ok\n";
    let matched = read == expect.len() && &buf[..expect.len()] == expect;
    ev_line!(
        "fs",
        "nvme read path=/nvme.txt bytes={} match={}",
        read,
        matched as u8
    );
    // Ghi tệp mới + barrier thật (`fsync`: commit + `dev.flush()`).
    let payload = b"vifast nvme write\n";
    // Ảnh runner seed lại mỗi lần chạy ⇒ tệp chưa tồn tại; `create` là đường duy nhất.
    let ino = match fs.create(b"/nvme-out.txt", SERVER_UID, INODE_FILE) {
        Ok(ino) => ino,
        Err(error) => {
            ev_line!("fs", "nvme write err=create e={:?}", error);
            return false;
        }
    };
    let written = match fs.write(ino, 0, payload, SERVER_UID) {
        Ok(written) => written,
        Err(error) => {
            ev_line!("fs", "nvme write err=io e={:?}", error);
            return false;
        }
    };
    let flushed = fs.fsync().is_ok();
    ev_line!(
        "fs",
        "nvme write path=/nvme-out.txt bytes={} flush={}",
        written,
        flushed as u8
    );
    matched && written == payload.len() && flushed
}

/// **`KT-866`** (`D-10`) — inode hiện tại của `/audit.log` (nếu có) để nhận diện hard-link
/// alias trên đường legacy shell (ghi/truncate qua alias vẫn bị chặn).
fn audit_ino(fs: &mut Fs<DiskSlot>) -> Option<u16> {
    fs.lookup(b"/audit.log", SERVER_UID).ok()
}

/// Trạng thái giao thức + đường dẫn đang nạp (bố cục y như `proc_fs::FsSvc`).
struct Svc {
    path: [u8; MAX_PATH],
    path_len: usize,
    path2: [u8; MAX_PATH],
    path2_len: usize,
    served: u64,
    errors: u64,
}

impl Svc {
    const fn new() -> Self {
        Self {
            path: [0; MAX_PATH],
            path_len: 0,
            path2: [0; MAX_PATH],
            path2_len: 0,
            served: 0,
            errors: 0,
        }
    }

    fn fail(&mut self, error: FsError) -> [u64; 4] {
        self.errors = self.errors.saturating_add(1);
        [ST_ERR | (err_code(error) << 8), 0, 0, 0]
    }

    /// `path` hiện nạp có đúng `/audit.log`? (kênh audit hệ thống — ghi không bump generation).
    fn is_audit_path(&self) -> bool {
        self.path_len == 10 && &self.path[..self.path_len] == b"/audit.log"
    }

    /// Một request của shell → **một** reply 4 word. Không bao giờ panic: mọi lỗi thành `ST_ERR`.
    ///
    /// **`KT-843`** (`DM-06`) — shell product-desktop đi đường legacy `OP_*`, gọi thẳng `Fs::*`
    /// (không qua `FsServer::write`). Đột biến **thành công** ở đây phải bump `root_gen` của
    /// `FsServer` — trừ ghi `/audit.log` — để poll `generation()` ở `termsrv` thấy thay đổi.
    fn request(&mut self, server: &mut FsServer<DiskSlot>, words: [u64; 4]) -> [u64; 4] {
        let head = words[0];
        let op = head & 0xff;
        let arg = (head >> 8) & 0xffff_ffff;
        let len = ((head >> 40) & 0xff) as usize;
        self.served = self.served.saturating_add(1);
        let mutates = matches!(op, OP_WRITE | OP_TRUNC | OP_MKDIR | OP_RM | OP_MV | OP_LN);
        let audit = self.is_audit_path();
        let fs = server.fs_mut();
        let reply = match op {
            OP_PATH => self.load_path(&words, len),
            OP_LS => self.ls(fs, arg as usize),
            OP_CAT => self.cat(fs, arg as usize),
            OP_WRITE => self.write(fs, arg as usize, len, [words[1], words[2], words[3]]),
            OP_TRUNC => self.trunc(fs, arg as usize),
            OP_STAT => self.stat(fs),
            OP_SYNC => self.sync(fs),
            OP_PATH2 => self.load_path2(&words, len),
            OP_MKDIR => self.mkdir(fs),
            OP_RM => self.rm(fs),
            OP_MV => self.mv(fs),
            OP_LN => self.ln(fs),
            OP_FSCK => self.fsck(fs),
            OP_STATFS => self.statfs(fs),
            _ => self.fail(FsError::Invalid),
        };
        // `ST_OK` thành công; bão hoà; đột biến `/audit.log` (ghi/truncate) không kích reload.
        let audit_write = audit && matches!(op, OP_WRITE | OP_TRUNC);
        if mutates && !audit_write && reply[0] & 0xff == ST_OK {
            server.bump_generation();
        }
        reply
    }

    /// Nối tối đa `len` B của tên từ 3 MR word vào buffer: `len == 0` = **bắt đầu mới**.
    fn load_path(&mut self, words: &[u64; 4], len: usize) -> [u64; 4] {
        if len == 0 {
            self.path_len = 0;
            return [ST_OK, 0, 0, 0];
        }
        let room = MAX_PATH.saturating_sub(self.path_len);
        // `len` đến từ U-mode (tối đa 255) ⇒ kẹp theo `room` **và** số byte thật trong 3 MR word
        // (bài học `KT-118`: trước đây `len = 25` làm tràn mảng ⇒ PANIC kernel).
        let len = core::cmp::min(len, core::cmp::min(room, REPLY_BYTES));
        let start = self.path_len;
        let mut index = 0usize;
        while index < len {
            let word = words[1 + index / 8];
            self.path[start + index] = (word >> ((index % 8) * 8)) as u8;
            index += 1;
        }
        self.path_len = start + len;
        [ST_OK, len as u64, 0, 0]
    }

    /// Bản sao đường dẫn đang nạp (phải tuyệt đối `/`).
    fn take_path(&self) -> Option<([u8; MAX_PATH], usize)> {
        if self.path_len == 0 || self.path[0] != b'/' {
            return None;
        }
        let mut copy = [0u8; MAX_PATH];
        copy[..self.path_len].copy_from_slice(&self.path[..self.path_len]);
        Some((copy, self.path_len))
    }

    fn load_path2(&mut self, words: &[u64; 4], len: usize) -> [u64; 4] {
        if len == 0 {
            self.path2_len = 0;
            return [ST_OK, 0, 0, 0];
        }
        let room = MAX_PATH.saturating_sub(self.path2_len);
        let len = core::cmp::min(len, core::cmp::min(room, REPLY_BYTES));
        let start = self.path2_len;
        let mut index = 0usize;
        while index < len {
            let word = words[1 + index / 8];
            self.path2[start + index] = (word >> ((index % 8) * 8)) as u8;
            index += 1;
        }
        self.path2_len = start + len;
        [ST_OK, len as u64, 0, 0]
    }

    fn take_path2(&self) -> Option<([u8; MAX_PATH], usize)> {
        if self.path2_len == 0 || self.path2[0] != b'/' {
            return None;
        }
        let mut copy = [0u8; MAX_PATH];
        copy[..self.path2_len].copy_from_slice(&self.path2[..self.path2_len]);
        Some((copy, self.path2_len))
    }

    fn ls(&mut self, fs: &mut Fs<DiskSlot>, index: usize) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        let root = match fs.lookup(&path[..path_len], SERVER_UID) {
            Ok(ino) => ino,
            Err(e) => return self.fail(e),
        };
        match fs.read_dir_entry_full(root, index) {
            Ok(None) => [ST_END, 0, 0, 0],
            Ok(Some((ino, name, len, kind))) => {
                let name_len = core::cmp::min(len, REPLY_BYTES);
                // `ino` ở byte cao của **word 0** (≤ 64 ⇒ 6 bit) — chép nguyên `proc_fs` cũ: để
                // `ino` ở `words[1]` sẽ OR vào tên (`KT-77c`).
                let mut words = [
                    ST_OK
                        | ((name_len as u64) << 8)
                        | ((kind as u64) << 16)
                        | (u64::from(ino) << 24),
                    0,
                    0,
                    0,
                ];
                let mut i = 0usize;
                while i < name_len {
                    words[1 + i / 8] |= u64::from(name[i]) << ((i % 8) * 8);
                    i += 1;
                }
                words
            }
            Err(e) => self.fail(e),
        }
    }

    fn cat(&mut self, fs: &mut Fs<DiskSlot>, offset: usize) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        let ino = match fs.lookup(&path[..path_len], SERVER_UID) {
            Ok(ino) => ino,
            Err(e) => return self.fail(e),
        };
        let info = match fs.info(ino) {
            Ok(info) => info,
            Err(e) => return self.fail(e),
        };
        if offset >= info.size as usize {
            return [ST_END, u64::from(info.size), 0, 0];
        }
        let mut buf = [0u8; REPLY_BYTES];
        let count = match fs.read(ino, offset, &mut buf, SERVER_UID) {
            Ok(n) => n,
            Err(e) => return self.fail(e),
        };
        let mut words = [ST_OK | ((count as u64) << 8), 0, 0, 0];
        let mut i = 0usize;
        while i < count {
            words[1 + i / 8] |= u64::from(buf[i]) << ((i % 8) * 8);
            i += 1;
        }
        words
    }

    fn write(
        &mut self,
        fs: &mut Fs<DiskSlot>,
        offset: usize,
        len: usize,
        data: [u64; 3],
    ) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        // **`KT-866`** (`D-10`) — legacy shell **không** có đường ghi/ghi đè `/audit.log`; kênh
        // audit chỉ append qua `fs.vidl` (`FsServer::write`, rule append-only). Chặn trước khi
        // `lookup`/`create` để shell cũng không tạo `/audit.log` giả.
        if protect::is_audit_path(&path[..path_len]) {
            return self.fail(FsError::NoAccess);
        }
        let len = core::cmp::min(len, REPLY_BYTES);
        let ino = match fs.lookup(&path[..path_len], SERVER_UID) {
            Ok(ino) => ino,
            Err(FsError::NotFound) => match fs.create(&path[..path_len], SERVER_UID, INODE_FILE) {
                Ok(ino) => ino,
                Err(e) => return self.fail(e),
            },
            Err(e) => return self.fail(e),
        };
        // Hard-link alias cùng inode với `/audit.log` cũng bị chặn.
        if audit_ino(fs) == Some(ino) {
            return self.fail(FsError::NoAccess);
        }
        let mut buf = [0u8; REPLY_BYTES];
        let mut i = 0usize;
        while i < len {
            buf[i] = (data[i / 8] >> ((i % 8) * 8)) as u8;
            i += 1;
        }
        match fs.write(ino, offset, &buf[..len], SERVER_UID) {
            Ok(n) => [ST_OK | ((n as u64) << 8), 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn trunc(&mut self, fs: &mut Fs<DiskSlot>, size: usize) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        let ino = match fs.lookup(&path[..path_len], SERVER_UID) {
            Ok(ino) => ino,
            Err(e) => return self.fail(e),
        };
        // **`KT-866`** (`D-10`) — shell không được truncate `/audit.log` (kể cả alias cùng inode).
        if protect::deny_truncate(
            protect::is_audit_path(&path[..path_len]) || audit_ino(fs) == Some(ino),
        ) {
            return self.fail(FsError::NoAccess);
        }
        match fs.truncate(ino, size, SERVER_UID) {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn stat(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        let ino = match fs.lookup(&path[..path_len], SERVER_UID) {
            Ok(ino) => ino,
            Err(e) => return self.fail(e),
        };
        match fs.info(ino) {
            Ok(info) => [
                ST_OK | ((info.kind as u64) << 8),
                u64::from(info.size),
                u64::from(ino),
                0,
            ],
            Err(e) => self.fail(e),
        }
    }

    /// `fsync`: commit journal + **flush thiết bị** (ranh giới bền của KT-75).
    fn sync(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        match fs.fsync() {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn mkdir(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        // **`KT-866`** (`D-10`) — không để shell chiếm đường dẫn kênh audit.
        if protect::deny_mkdir(&path[..path_len]) {
            return self.fail(FsError::NoAccess);
        }
        match fs.mkdir(&path[..path_len], SERVER_UID) {
            Ok(_) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn rm(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        // **`KT-866`** (`D-10`) — không xoá `/audit.log` từ shell.
        if protect::deny_unlink(&path[..path_len]) {
            return self.fail(FsError::NoAccess);
        }
        match fs.unlink(&path[..path_len], SERVER_UID) {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn mv(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let (Some((src, src_len)), Some((dst, dst_len))) = (self.take_path(), self.take_path2())
        else {
            return self.fail(FsError::Invalid);
        };
        // **`KT-866`** (`D-10`) — không đổi tên `/audit.log` (nguồn hoặc đích).
        if protect::deny_rename(&src[..src_len], &dst[..dst_len]) {
            return self.fail(FsError::NoAccess);
        }
        match fs.rename(&src[..src_len], &dst[..dst_len], SERVER_UID) {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn ln(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let (Some((src, src_len)), Some((dst, dst_len))) = (self.take_path(), self.take_path2())
        else {
            return self.fail(FsError::Invalid);
        };
        // **`KT-866`** (`D-10`) — không tạo alias mới trỏ tới `/audit.log`.
        if protect::deny_link(&src[..src_len], &dst[..dst_len]) {
            return self.fail(FsError::NoAccess);
        }
        if let Ok(ino) = fs.lookup(&src[..src_len], SERVER_UID) {
            if audit_ino(fs) == Some(ino) {
                return self.fail(FsError::NoAccess);
            }
        }
        match fs.link(&src[..src_len], &dst[..dst_len], SERVER_UID) {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn fsck(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        match fs.fsck() {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn statfs(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let (used, total) = fs.usage();
        [
            ST_OK,
            u64::from(used),
            u64::from(total),
            vifast_fs::BLOCK_SIZE as u64,
        ]
    }
}

// ---------------------------------------------------------------------------------------------
// `_start` + vòng đời
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn _start() -> ! {
    entry(rt_main)
}

fn get_address(inv: &mut SysInvoke, slot: u16) -> u64 {
    match inv.invoke(u64::from(slot), GET_ADDRESS, [0; 4]) {
        Ok((_, pa)) => pa,
        Err(code) => {
            ev_line!("fs", "no device getaddress_err={} slot={}", code, slot);
            vifast_user_abi::exit(EXIT_GETADDRESS)
        }
    }
}

fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
    let mut inv = SysInvoke;

    // (1) `Frame.GetAddress(38)` ⇒ PA **thật** của ECAM (0 hằng PA trong driver).
    let ecam_pa = get_address(&mut inv, PCI_ECAM);
    // (2) Map 2 MiB ECAM vào VSpace của chính fs_qemu (`MR0` = ô 35).
    if let Err(code) = inv.invoke(
        u64::from(PCI_ECAM),
        MAP,
        [u64::from(SELF_VSPACE), ECAM_VA, ECAM_FLAGS, 0],
    ) {
        ev_line!("fs", "no device ecam_pa=0x{:x} map_err={}", ecam_pa, code);
        vifast_user_abi::exit(EXIT_MAP);
    }
    let Ok(region) = MmioRegion::new(ECAM_VA as usize, ECAM_BYTES) else {
        ev_line!("fs", "no device ecam_pa=0x{:x} mmio_err", ecam_pa);
        vifast_user_abi::exit(EXIT_MMIO);
    };
    let Ok(ecam) = Ecam::new(region) else {
        ev_line!("fs", "no device ecam_pa=0x{:x} ecam_err", ecam_pa);
        vifast_user_abi::exit(EXIT_MMIO);
    };
    // **`KT-447`** (`D2-314`) — có **thiết bị NVMe** trên bus không? Đây là **điều kiện đo được**
    // quyết định vòng phục vụ còn phải poll `ns.vidl` hay không:
    //   * **có** NVMe ⇒ `nvmesrv` (ai đó `run`) đăng ký tên `blk` **sau** khi shell nạp nó, nên
    //     server phải còn lượt để poll `ns.vidl` mỗi lượt (đường `NBRecv` + `Yield` của
    //     `KT-423h`) — `Recv` chặn lúc này sẽ **không bao giờ** được đánh thức (kernel không có
    //     timeout), tức mount NVMe không chạy;
    //   * **không** NVMe (`bench-fs`/`vishell`: chỉ `virtio-blk`) ⇒ không bao giờ có tên `blk`
    //     ⇒ `Recv(FS, FS_REPLY_SLOT)` chặn **ngay từ lượt đầu** (đường `Call` chặn, `turns = 0`).
    // Quét **trước** khi gỡ mapping ECAM (`KT-429` trả lại ô `MAX_MAPPINGS` cho `exec`).
    let nvme_present = ecam.find(vifast_pcidrv::Match::NVME).is_some();
    ev_line!(
        "fs",
        "nvme_present={} (1 = con poll ns.vidl truoc khi mount, 0 = Recv chan)",
        nvme_present as u8
    );

    // (2b) `Frame.GetAddress(39)` ⇒ PA **thật** của BAR, rồi `Frame.Map` 2 MiB tại `BAR_VA`
    //      (ô 39 là **Frame** `add_boot_frame` — không cần `Untyped` Device, khe 6/6).
    let bar_pa = get_address(&mut inv, PCI_MMIO);
    if let Err(code) = inv.invoke(
        u64::from(PCI_MMIO),
        MAP,
        [u64::from(SELF_VSPACE), BAR_VA, ECAM_FLAGS, 0],
    ) {
        ev_line!("fs", "no device bar_pa=0x{:x} map_err={}", bar_pa, code);
        vifast_user_abi::exit(EXIT_MAP);
    }

    // (3) Driver đầy đủ: PCI (ECAM) ⇒ BAR đã map ⇒ DMA ⇒ virtqueue ⇒ `Blk::init`.
    // **`KT-456`** — `with_ios` + `with_iova`: khi ảnh có `virtio-iommu` (kernel `iommu::init` OK)
    // driver **tự** `Retype(IOSpace)` → `Attach(bdf blk)` → `Frame.MapIo(arena, IOVA ≠ PA)`, rồi
    // chạy ca âm canary + đối chứng dương. Vắng IOMMU (`NotSupported 18`) ⇒ `IOVA = PA` như cũ
    // (0 đổi byte/hành vi của ảnh Mission `product-all`).
    let plan = OpenPlan::new(BAR_VA, SLOT_BAR_FRAME, DMA_VA, SLOT_DMA_FRAME)
        .with_ios(SLOT_IOSPACE)
        .with_iova(DMA_IOVA);
    let mut dev = match Blksrv::new_mapped(&caps, &ecam, &mut inv, &plan, bar_pa) {
        Ok(dev) => dev,
        Err(error) => {
            // Thiếu thiết bị đĩa là **đường bình thường** của ảnh không `-drive` (boot tiếp):
            // in `# fs: no device` để runner ca âm khẳng định **không** có dòng `# fs: mount`.
            ev_line!(
                "fs",
                "no device ecam_pa=0x{:x} err={} stage={} code={}",
                ecam_pa,
                error.name(),
                error.stage().unwrap_or("-"),
                match error.abi_code() {
                    Some(code) => code as i64,
                    None => -1,
                }
            );
            vifast_user_abi::exit(0);
        }
    };
    // **`KT-474b`** — đọc `Interrupt Pin` của **config space thật** NGAY (ECAM sắp bị gỡ): line
    // PLIC của INTx phải suy từ đây, không đoán hằng (`KT-474` đã kiểm bảng swizzle QEMU `virt`).
    let report = dev.report();
    #[cfg(blk_irq)]
    let irq_pin = match vifast_pcidrv::scan::Bdf::new(report.bus, report.dev, report.func) {
        Some(bdf) => vifast_blksrv::interrupt_pin(&ecam, bdf),
        // Không dựng được BDF (bus/dev/func sai) ⇒ `0` = "không dùng INTx" ⇒ bind **thất bại có
        // tên** ở `bind_blk_irq` (`interrupt_pin`) rồi rơi về poll — fail-closed, không đoán line.
        None => 0,
    };
    // (3b) **`KT-429`** — **gỡ mapping ECAM**: 2 MiB ECAM chỉ dùng để **quét PCI một lần** ở trên
    //      (`Blksrv::new_mapped` đã lấy xong BDF/BAR); giữ mapping này ăn **một ô
    //      `MAX_MAPPINGS` toàn máy** suốt phiên, mà trần 64 là hằng cứng — `Tcb.Exec` của ảnh
    //      con cần đủ ô cho ảnh mới (đo được: thiếu một ô ⇒ `# product exec: err=3`). Gỡ ngay
    //      sau khi driver mở xong, cap `Frame` ở ô 38 giữ nguyên (không có đường đọc ECAM sau).
    let unmapped = syscall7(
        SYS_CALL,
        u64::from(PCI_ECAM),
        info(FRAME_UNMAP_METHOD, 0, false, 2),
        u64::from(SELF_VSPACE),
        ECAM_VA,
        0,
        0,
    );
    let sectors = dev.capacity_sectors();
    ev_line!(
        "blk",
        "ecam_unmap={} (tra lai o MAX_MAPPINGS cho anh exec)",
        (unmapped[0] == 0) as u8
    );
    ev_line!(
        "blk",
        "bdf={}:{}.{} vendor=0x{:04x} device=0x{:04x} class=0x{:06x}",
        report.bus,
        report.dev,
        report.func,
        report.vendor,
        report.device,
        0x010000
    );
    match dev.iommu() {
        Some(proof) => ev_line!(
            "blk",
            "bar={} base=0x{:x} size={} va=0x{:x} iova=0x{:x} pa=0x{:x} distinct={}",
            report.bar_index,
            dev.bar_pa(),
            report.bar_size,
            dev.bar_va(),
            proof.iova,
            proof.pa,
            (proof.iova != proof.pa) as u8
        ),
        None => ev_line!(
            "blk",
            "bar={} base=0x{:x} size={} va=0x{:x} iova=pa",
            report.bar_index,
            dev.bar_pa(),
            report.bar_size,
            dev.bar_va()
        ),
    }
    // **`KT-456`** — bằng chứng **bảo vệ DMA thật** (một dòng, in từ biến đo — `D2-102`):
    // `iova != pa` (dịch địa chỉ thật), ca âm `canary_intact=1` (IOMMU chặn DMA khi gỡ mapping),
    // đối chứng dương `positive=1` (map lại ⇒ cùng request đọc thành công). `ok=1` ⇔ cả ba.
    match dev.iommu() {
        Some(proof) => {
            let ok = proof.iova != proof.pa && proof.canary_intact && proof.positive;
            ev_line!(
                "iommu",
                "retype=0 attach=1 domain={} iova=0x{:x} pa=0x{:x} distinct={} blocked={} canary_intact={} positive={} ok={}",
                proof.domain,
                proof.iova,
                proof.pa,
                (proof.iova != proof.pa) as u8,
                proof.blocked as u8,
                proof.canary_intact as u8,
                proof.positive as u8,
                ok as u8
            );
        }
        None => ev_line!("iommu", "unavailable (IOVA = PA, khong co virtio-iommu)"),
    }
    ev_line!(
        "blk",
        "cap={} q={} ver1=1 flush={} dma_pa=0x{:x}",
        report.notify_mul,
        report.queue_size,
        dev.flush_ok() as u8,
        dev.report().bar_base
    );

    // (4) **CẢNH BÁO `KT-422b`** — `vifast-fs` gọi `dev.flush()` trong MỖI `commit()`: thiếu
    //     `VIRTIO_BLK_F_FLUSH` thì mọi write/mkdir/unlink đỏ (`Unsupported ⇒ FsError::Io`).
    //     Kiểm **trước** format/mount, fail-closed có tên.
    if !dev.flush_ok() {
        ev_line!("fs", "driver flush_feature=0 err=no_flush (vifast-fs commit can flush)");
        vifast_user_abi::exit(EXIT_FLUSH);
    }

    // (5) Volume: format nếu superblock chưa hợp lệ (boot đầu), rồi mount. `SectorDisk` của
    //     `vifast-fssrv` là cầu `SectorDevice` → `BlockDev` (một nguồn với host test).
    // **`KT-474b`** (Đợt 3b `D2-323`) — **đường ngắt thật** của `virtio-blk`: `GetLine` →
    // `SetNotification` → mỗi request `Notification.Wait` (thay poll `used->idx`). Bind **trước**
    // mount ⇒ mọi thao tác FS (kể cả `flush()` trong mỗi `commit()`) đi qua ngắt. Ca âm
    // `blk-no-irq`/thiết bị không INTx ⇒ `# blk: irq none …` rồi **poll có trần** (fail-closed:
    // không bật line, không nuốt ngắt, vẫn đọc được).
    #[cfg(blk_irq)]
    let irq_wait = match bind_blk_irq(&mut inv, report.dev, irq_pin) {
        Ok((line, pin, handler)) => {
            ev_line!(
                "blk",
                "irq line={} pin={} handler={} bound=1 mode=notification",
                line,
                pin,
                handler
            );
            Some(BlkWake {
                inv: SysInvoke,
                handler,
            })
        }
        Err((stage, code)) => {
            ev_line!("blk", "irq none stage={} code={} mode=poll", stage, code);
            None
        }
    };
    /// **`KT-474b`** — ảnh không bật `--cfg blk_irq` (Mission `product-all`) **không** bind ngắt:
    /// giữ nguyên đường poll cũ từng byte (`D2-323`: tính năng của ảnh khác không đổi ảnh xanh).
    #[cfg(not(blk_irq))]
    let irq_wait: Option<BlkWake> = None;
    let mut disk = SectorDisk::new(BlkVol {
        dev,
        irq_wait,
    });
    // Superblock của FS v3/v4 nằm ở **block 1** (`VF04` magic — `ktest_vblk` cũ đọc `lba1_magic`).
    let mut probe = [0u8; vifast_fs::BLOCK_SIZE];
    let formatted = match vifast_fs::BlockDev::read(&mut disk, 1, &mut probe) {
        Ok(()) => &probe[..4] == b"VF04",
        Err(_) => false,
    };
    ev_line!("fs", "probe block1_magic={:02x}{:02x}{:02x}{:02x} formatted={}", probe[0], probe[1], probe[2], probe[3], formatted as u8);
    if !formatted {
        // **`KT-422c`** — đĩa chưa format: **không** tự format trong ảnh sản phẩm (đĩa do
        // `vifast-fsutil` seed ở runner, một nguồn định dạng); in lý do có tên rồi thoát — đường
        // `format` là chính sách của runner/`fsutil`, không phải của server U-mode.
        ev_line!("fs", "unformatted block1 khong phai VF04 (runner phai seed bang vifast-fsutil)");
        vifast_user_abi::exit(EXIT_FORMAT);
    }
    ev_line!("fs", "mount begin");
    // **`KT-422c`** — `Fs` **một bản** ở `.bss`: gắn đĩa rồi `initialize()` **tại chỗ** (thay
    // `Fs::mount` trả-theo-giá-trị: 2–3 bản 13,4 KiB trên stack ⇒ tràn ~50 KiB).
    let fs = FS.get_mut().fs_mut();
    fs.dev_mut().set(disk);
    if let Err(error) = fs.initialize() {
        ev_line!("fs", "mount err={:?}", error);
        vifast_user_abi::exit(EXIT_MOUNT);
    }
    let (used, total) = fs.usage();
    ev_line!(
        "fs",
        "medium=virtio-blk sectors={} formatted={} used={} total={}",
        sectors,
        formatted as u8,
        used,
        total
    );
    // **`KT-474b`** — phép đo **A/B** của đường ngắt khối, in ngay sau mount (mọi thao tác I/O của
    // mount đã đi qua đường này): `irq_wakes` > 0 ⇔ driver được đánh thức **bởi ngắt thật**;
    // `polls` = số vòng quay `used->idx` vô ích (đường poll cũ: hàng nghìn; đường ngắt: ~0).
    #[cfg(blk_irq)]
    ev_line!(
        "blk",
        "irq_wakes={} irq_timeouts={} acks={} isr_hits={} polls={} ack_err={}",
        WAKE.load(core::sync::atomic::Ordering::Relaxed),
        TIMEOUTS.load(core::sync::atomic::Ordering::Relaxed),
        ACKS.load(core::sync::atomic::Ordering::Relaxed),
        ISR_HITS.load(core::sync::atomic::Ordering::Relaxed),
        vifast_blksrv::total_polls(),
        ACK_ERR.load(core::sync::atomic::Ordering::Relaxed)
    );
    ev_line!(
        "fs",
        "mount ok replay={} migrated={} flush=1",
        fs.replayed(),
        fs.migrated() as u8
    );

    // (6) Vòng phục vụ thật — `NB_Recv` + `Yield`: mỗi request của shell = một lượt nhận + một
    // `NBSend` reply. Server **sống tới khi ảnh halt** (không tự `Exit`: shell chỉ gửi request FS
    // sau khi các bước boot khác xong). Lượt rỗng không đốt CPU: `Busy` (14) ⇒ `Yield` ngay.
    //
    // **`KT-422c`** — **GỐC của lỗi `NB_Recv` trả 5 (`InvalidArgument`)**: `vifast_rt::entry` gọi
    // `init_ipc_buffer()` (magic `b"KT67b"` + window **toàn 0**) cho **mọi** ELF U-mode; kernel
    // (`syscall.rs::apply_ipc_header` → `Machine::set_recv_window_for`) từ chối header có **hai
    // CPTR trùng nhau** (`queue.rs`: `if window[..i].contains(w) ⇒ InvalidArgument`). Window toàn 0
    // ⇒ 4 lần cùng ô 0; window `[ep::FS_U64; 4]` (bản sửa trước) ⇒ 4 lần cùng ô 7 — **cả hai**
    // đều bị từ chối **trước khi** `nb_recv` chạm hàng đợi, nên server không bao giờ thấy request
    // dù shell `NBSend` trả 0. Vì vậy 4 CPTR phải **khác nhau** (đúng như `netsrv_qemu.rs`:
    // `[9, 15, 4, 10]`): ô 7 (request), ô 4 (reply), hai ô trống 11/12 làm đích dự phòng cho cap
    // nhận (giao thức FS của shell **không** chuyển cap nên chúng chỉ cần hợp lệ trong cnode).
    let window: [u64; MAX_CAPS] = [
        SLOT_WINDOW_NVME0,
        SLOT_WINDOW_NVME1,
        SLOT_WINDOW_NVME2,
        SLOT_WINDOW_NVME3,
    ];
    set_recv_window(window);
    // **`KT-423h`** — chờ `nvmesrv` (`run`) đăng ký `blk` trên kênh `ns.vidl` rồi mount volume
    // NVMe **qua `blk.vidl`** (`IpcBlk`). Boot không có `-device nvme` không ai gửi ⇒ `NB_Recv`
    // trả `Busy` mỗi lượt (không đổi hành vi đường virtio-blk).
    let mut nvme_state: u8 = 0;
    let mut lookup_ticks = 0u64;
    let mut ns_absent = false;
    let mut ns_probed = false;
    let mut svc = Svc::new();
    let mut turns = 0u64;
    let mut announced = false;
    let mut recv_ok = false;
    let mut reply_ok = false;
    let mut reply_err = false;
    let mut recv_err = 0u64;
    loop {
        // **`KT-425`** — tra `blk` với **namesrv thật**; có cap thì mount NVMe ngay (các lượt
        // `read`/`write` của `blk.vidl` chạy `NBSend`/`NBRecv` + `Yield`, nên `nvmesrv` có lượt
        // phục vụ). Xong/không xong đều đóng vòng bằng `BLK_DONE`.
        //
        // **Trước khi xác nhận namesrv sống**, tra **mỗi lượt** (không phải mỗi 64): `Call` vào
        // cap `NS_EP` **vắng** trả `InvalidCapability` ngay (không chặn), còn lượt đầu sau khi
        // namesrv nạp (ngay sau `exec`, trước lượt đầu của nó và của `nvmesrv`) cho ca âm
        // `SlotEmpty` **tất định** — fssrv nhận lượt trước `nvmesrv` trong cùng vòng. Thấy
        // namesrv trả lời rồi thì giãn về mỗi 64 lượt (poll `SlotEmpty` = chờ `nvmesrv`).
        // **`KT-447`** (`D2-314`) — `poll_ns` ⇔ ảnh **có** thiết bị NVMe **và** chưa mount xong:
        // chỉ lúc đó vòng phục vụ mới phải giữ lượt để poll `ns.vidl` (đường `NBRecv` + `Yield`
        // của `KT-423h`). Mọi trường hợp còn lại (không có NVMe — `bench-fs`/`vishell`; hoặc đã
        // mount/đã hỏng) chuyển hẳn sang `Recv` **chặn** + reply slot ⇒ `Call` của client chặn
        // thật, `IpcStats.turns = 0` (không poll).
        let poll_ns = nvme_present && nvme_state == 0;
        if poll_ns {
            lookup_ticks += 1;
        }
        if poll_ns && (!ns_probed || lookup_ticks % 64 == 1) {
            match lookup_blk() {
                Ok(cap) => {
                    ns_probed = true;
                    let mounted = nvme_mount_and_verify(&mut inv, cap);
                    nvme_state = if mounted { 1 } else { 2 };
                    let done = info(BLK_DONE_LABEL, 0, false, 0);
                    let _ = syscall7(SYS_NB_SEND, ep::BLK_REQ_U64, done, 0, 0, 0, 0);
                }
                Err(NsError::Missing) => {
                    // Ca âm **có tên**: namesrv sống, `blk` chưa đăng ký (`nvmesrv` chưa chạy) —
                    // in **một** lần (runner neo dòng này), sau đó chỉ chờ.
                    if !ns_probed {
                        ns_probed = true;
                        ev_line!("fs", "ns lookup name=blk err=SlotEmpty failclosed=1");
                    }
                }
                // **`KT-425`** — namesrv nạp **sau** `exec` thành công đầu tiên (ngân sách
                // object/mapping của ảnh): `NoService` (không có cap `NS_EP` hoặc chưa có server)
                // ⇒ **chờ**, không mount nửa đường; lỗi khác (transport/reply hỏng) ⇒ fail-closed.
                Err(NsError::NoService) => {
                    if !ns_absent {
                        ns_absent = true;
                        ev_line!("fs", "ns lookup name=blk err=InvalidCapability(1) waiting=1");
                    }
                }
                Err(error) => {
                    ev_line!(
                        "fs",
                        "ns lookup name=blk err={}({}) failclosed=1",
                        error.name(),
                        error.code()
                    );
                    nvme_state = 2;
                }
            }
        }
        // Nhận **một** message:
        //   * `poll_ns` ⇒ `NB_Recv` + `Yield` (đường `KT-423h`: server còn lượt để poll `ns.vidl`);
        //     `Busy` (14) = hàng rỗng (chưa có request), **không** phải lỗi.
        //   * `!poll_ns` ⇒ `Recv` **CHẶN** kèm reply slot ô [`FS_REPLY_SLOT`]. Chỉ đường này
        //     kernel mới cài reply cap của người gọi `Call` vào ô đó (`core_ipc::recv` →
        //     `require_cap_type(…, ObjType::Reply)`), nên client `Call` **ngủ trong kernel** tới
        //     khi có reply — không `NBRecv`/`Yield` ⇒ `IpcStats.turns = 0`.
        let r = if poll_ns {
            syscall7(SYS_NB_RECV, ep::FS_U64, 0, 0, 0, 0, 0)
        } else {
            syscall7(SYS_RECV, ep::FS_U64, FS_REPLY_SLOT, 0, 0, 0, 0)
        };
        if r[0] != 0 {
            // Lỗi khác `Busy` (vd 5 `InvalidArgument` của header/window) in **một lần** có tên;
            // `Recv` chặn lỗi ⇒ nhường lượt rồi thử lại (không treo ảnh, không đoán message).
            if r[0] != NB_RECV_BUSY && recv_err == 0 {
                recv_err = r[0];
                ev_line!(
                    "fs",
                    "recv err={} chan={} (chap nhan duoc: 5 = header/window)",
                    r[0],
                    (!poll_ns) as u8
                );
            }
            yield_now();
            continue;
        }
        let label = vifast_user_abi::info_label(r[2]);
        let length = vifast_user_abi::info_length(r[2]);
        let words = [r[3], r[4], r[5], r[6]];
        if turns == 0 {
            ev_line!("fs", "recv label=0x{:x} mr0=0x{:x} info=0x{:x}", label, words[0], r[2]);
        }
        // **`KT-429`** — hai giao thức trên **cùng** endpoint `fs` (slot 7): `FS_REQ` (legacy của
        // shell, `OP_*` nằm trong MR0) và `fs.vidl` (nhãn = id method 0..=9, buffer đi bằng
        // **buffer cap** của client). Nhãn lạ ⇒ đếm lỗi, không trả lời (client tự fail-closed).
        let is_vidl = label <= FS_VIDL_MAX_LABEL;
        if u64::from(label) != FS_REQ && !is_vidl {
            svc.errors = svc.errors.saturating_add(1);
            continue;
        }
        if !recv_ok && !is_vidl {
            recv_ok = true;
            ev_line!(
                "fs",
                "recv ok label=0x{:x} len={} (NBSend cua shell da vao hang)",
                label,
                length
            );
        }
        turns = turns.saturating_add(1);
        let (raw, reply) = if is_vidl {
            // **`KT-429`** — nhánh `fs.vidl`: map buffer cap của client (nếu request mang cap)
            // rồi để `fssrv::wire::handle` phục vụ 10 method trên **cùng** volume.
            let mapped = map_client_buffer(r[2]);
            // Ca âm **có tên**: client gửi cap nhưng **không** map được (không phải `Frame`,
            // thiếu quyền, …) ⇒ `ERR + InvalidCapability` (1) — không lộ oracle, không treo.
            // `status = ERR` (2) | `InvalidCapability` (1) << 8 — đúng `status | value << 8`
            // của `fs.vidl` (một nguồn: `fssrv::status::err_code`).
            // Staging 512 B **trên stack**: ảnh `fs_qemu` chỉ có 4 trang stack, nên vùng đệm
            // phải theo trần buffer của `fs.vidl` phía client (`u1b_std::fs::MAX_IO = 512`,
            // `KT-428` hạ trần vì stack ảnh `exec` 1 trang). Request dài hơn ⇒ `InvalidArgument`
            // của `wire::handle` (fail-closed), không tràn stack.
            let mut stage = [0u8; CLIENT_STAGE_BYTES];
            let (raw, mr) = match mapped {
                ClientBuf::BadCap => (info(label | fsw::REPLY_BIT, 0, false, 1), [0x102, 0, 0, 0]),
                ClientBuf::NoCap => wire::handle(FS.get_mut(), 0, label, length, &words, None),
                ClientBuf::Mapped(ref region) => {
                    // `write` cần dữ liệu **trong** buffer ⇒ chép vào trước; `read` cần dữ liệu
                    // server ghi ⇒ chép ra sau. Chép **cả hai chiều** cho mọi method có buffer:
                    // một đường, không nhánh theo method (lỗi chép ⇒ `InvalidCapability`).
                    if !stage_in(region, &mut stage) {
                        (info(label | fsw::REPLY_BIT, 0, false, 1), [0x102, 0, 0, 0])
                    } else {
                        // badge: endpoint chưa `Mint` badge ⇒ **0** cho mọi client (`fs.vidl`: fd
                        // thuộc badge; 0 = một tenant duy nhất — đúng ảnh một-client này).
                        let out = wire::handle(
                            FS.get_mut(),
                            0,
                            label,
                            length,
                            &words,
                            Some(&mut stage[..]),
                        );
                        if stage_out(region, &stage) {
                            out
                        } else {
                            (info(label | fsw::REPLY_BIT, 0, false, 1), [0x102, 0, 0, 0])
                        }
                    }
                }
            };
            // Giải phóng **sau** khi `handle` xong: `Frame.Unmap` + trả cap về kernel
            // (`CNode.Delete`) ⇒ ô window[0] trống cho request kế (xem đầu khối).
            if matches!(mapped, ClientBuf::Mapped(_)) {
                let _ = unmap_client_frame();
            }
            if !matches!(mapped, ClientBuf::NoCap) {
                let _ = drop_window_cap();
            }
            (raw, mr)
        } else {
            let reply = svc.request(FS.get_mut(), words);
            let len = reply_len(&reply);
            (info(FS_REPLY as u32, 0, false, len), reply)
        };
        // Trả lời **theo đúng đường của người gửi**:
        //
        // * **`fs.vidl`** (**`KT-447`**) — client dùng `Call` chặn ⇒ reply đi **reply cap** mà
        //   kernel cài ở ô [`FS_REPLY_SLOT`] (`Send` trên `Reply` giao **thẳng** cho caller đang
        //   `BlockedOnReply` rồi đánh thức nó). Không vòng poll, không `Yield`: ô 33 **luôn** giữ
        //   object `Reply` nên không có "ô đích bận" như receive window.
        // * **`FS_REQ`** (legacy của shell) — đường cũ, **giữ nguyên**: shell `NBSend` request rồi
        //   `NBRecv(ep::REPLY_U64)`; server `NBSend` reply có hạn + `Yield` (IPC của ảnh không
        //   chặn được đường này). Bất biến: `FS_REQ` chỉ đi bằng `NBSend` (`shell.rs`), `fs.vidl`
        //   chỉ đi bằng `Call` (`u1b-std` mặc định `Blocking`) — trộn hai chiều là lỗi giao thức.
        if is_vidl {
            let sent = syscall7(
                SYS_SEND,
                FS_REPLY_SLOT,
                raw,
                reply[0],
                reply[1],
                reply[2],
                reply[3],
            );
            if sent[0] == 0 {
                if !reply_ok {
                    reply_ok = true;
                    ev_line!(
                        "fs",
                        "reply ok label=0x{:x} len={} chan=1",
                        info_label(raw),
                        info_length(raw)
                    );
                }
            } else {
                svc.errors = svc.errors.saturating_add(1);
                if !reply_err {
                    reply_err = true;
                    ev_line!(
                        "fs",
                        "reply chan err={} label=0x{:x}",
                        sent[0],
                        info_label(raw)
                    );
                }
            }
        } else {
            // **`KT-422c`** — reply cũng **không chặn được** (IPC của kernel là `NB_*`): gửi lại
            // có hạn + `Yield` cho tới khi client vào `NBRecv(ep::REPLY_U64)`; hết hạn thì đếm lỗi
            // và bỏ reply (client in lỗi có tên — fail-closed, không treo).
            let mut budget = REPLY_BUDGET;
            loop {
                let sent = syscall7(
                    SYS_NB_SEND,
                    ep::REPLY_U64,
                    raw,
                    reply[0],
                    reply[1],
                    reply[2],
                    reply[3],
                );
                if sent[0] == 0 {
                    if !reply_ok {
                        reply_ok = true;
                        ev_line!(
                            "fs",
                            "reply ok label=0x{:x} len={}",
                            info_label(raw),
                            info_length(raw)
                        );
                    }
                    break;
                }
                budget -= 1;
                if budget == 0 {
                    svc.errors = svc.errors.saturating_add(1);
                    break;
                }
                vifast_user_abi::yield_now();
            }
        }
        if !announced {
            announced = true;
            ev_line!(
                "fs",
                "serve turns={} served={} errors={} fds=0 chan={}",
                turns,
                svc.served,
                svc.errors,
                if poll_ns { "nb" } else { "recv" }
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// **`KT-429`** (`D2-286`) — buffer cap của client cho `fs.vidl`: map → dùng → unmap (+ trả cap).
//
// Vì sao **không** `DmaRegion`/`DmaBuf` của runtime: đường đó kéo theo `Frame.GetAddress` +
// bảng IOVA + token (≈ 2 trang `.text` của ảnh — `MAX_MAPPINGS` là trần cứng, mỗi trang của
// `fs_qemu` ăn một ô mapping **toàn máy**). Ở đây server **chỉ** cần cửa sổ đọc/ghi trên **một**
// trang RAM đã map, nên dùng lại [`MmioRegion`] (đã có trong ảnh cho Frame chia sẻ `blk.vidl`)
// + staging 4 KiB trên stack: `Frame.Map` → chép vào → `wire::handle` → chép ra → `Frame.Unmap`.
// Bất biến: **một** mapping sống tại một thời điểm, không giữ qua request.
// ---------------------------------------------------------------------------------------------

/// Kết quả map buffer của **một** request `fs.vidl`.
enum ClientBuf {
    /// Request **không** mang cap (method không cần buffer: `open`/`close`/`mkdir`/`unlink`/…).
    NoCap,
    /// Cap `Frame` đã map vào VSpace của server — cửa sổ đọc/ghi ở [`CLIENT_BUF_VA`].
    Mapped(MmioRegion),
    /// Request **có** cap nhưng map hỏng (không phải `Frame`, thiếu quyền, …) ⇒ ca âm có tên.
    BadCap,
}

/// `Frame.Map(buffer, self_vspace, va, R|W|U)` — map cap buffer của client vào VSpace server.
fn map_client_buffer(raw_info: u64) -> ClientBuf {
    if info_caps(raw_info) == 0 {
        return ClientBuf::NoCap;
    }
    let mapped = syscall7(
        SYS_CALL,
        SLOT_WINDOW_NVME0,
        info(FRAME_MAP_METHOD, 0, false, 3),
        u64::from(SELF_VSPACE),
        CLIENT_BUF_VA,
        CLIENT_BUF_FLAGS,
        0,
    );
    if mapped[0] == 0 {
        if let Ok(region) = MmioRegion::new(CLIENT_BUF_VA as usize, CLIENT_BUF_BYTES) {
            return ClientBuf::Mapped(region);
        }
        let _ = unmap_client_frame();
    }
    // Không map được (cap không phải `Frame`/thiếu quyền/cửa sổ sai) ⇒ **trả cap** để request kế
    // còn ô nhận (kernel bỏ qua cap khi ô đích bận — xem đầu khối), rồi báo ca âm cho caller.
    let _ = drop_window_cap();
    ClientBuf::BadCap
}

/// `Frame.Unmap(buffer, self_vspace, va)` — gỡ mapping **một** trang vừa map cho request.
fn unmap_client_frame() -> bool {
    let r = syscall7(
        SYS_CALL,
        SLOT_WINDOW_NVME0,
        info(FRAME_UNMAP_METHOD, 0, false, 2),
        u64::from(SELF_VSPACE),
        CLIENT_BUF_VA,
        0,
        0,
    );
    r[0] == 0
}

/// `CNode.Delete(slot)` trên cspace **của server** — trả cap buffer về kernel (ô window[0]).
fn drop_window_cap() -> bool {
    let r = syscall7(
        SYS_CALL,
        SLOT_CSPACE,
        info(CNODE_DELETE_METHOD, 0, false, 1),
        SLOT_WINDOW_NVME0,
        0,
        0,
        0,
    );
    r[0] == 0
}

/// Chép `[0, stage)` từ cửa sổ mapped **vào** stage (little-endian từng `u64`, 0 unsafe).
fn stage_in(region: &MmioRegion, stage: &mut [u8]) -> bool {
    let mut index = 0usize;
    while index + 8 <= stage.len() {
        let Ok(word) = region.read_u64(index) else {
            return false;
        };
        stage[index..index + 8].copy_from_slice(&word.to_le_bytes());
        index += 8;
    }
    true
}

/// Chép `stage` **ra** cửa sổ mapped (cùng bố cục little-endian của [`stage_in`]).
fn stage_out(region: &MmioRegion, stage: &[u8]) -> bool {
    let mut index = 0usize;
    while index + 8 <= stage.len() {
        let mut word = [0u8; 8];
        word.copy_from_slice(&stage[index..index + 8]);
        if region.write_u64(index, u64::from_le_bytes(word)).is_err() {
            return false;
        }
        index += 8;
    }
    true
}

/// Số MR word **có nghĩa** của một reply 4 word (0..4) — shell lọc theo `length`.
fn reply_len(words: &[u64; 4]) -> u8 {
    if words[3] != 0 {
        4
    } else if words[2] != 0 {
        3
    } else if words[1] != 0 {
        2
    } else if words[0] != 0 {
        1
    } else {
        0
    }
}

/// Giữ chỗ cho các hằng chưa dùng ở nhánh ảnh không có đĩa (biên dịch sạch, 0 warning chết).
const _: (u64, u64, u64) = (ST_NOFS as u64, OP_WRITE, OP_FSCK);
const _: (u64, u64) = (INODE_DIR as u64, INODE_SYMLINK as u64);
