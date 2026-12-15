// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-77b** — bố cục cspace + nhãn message **dùng chung** giữa ảnh test (`proc_demo`) và ảnh
//! sản phẩm có shell (`proc_rt`).
//!
//! # Vì sao tệp này tồn tại
//!
//! Ba chương trình U-mode (`procsrv`, `shell`, `child`) được biên dịch **riêng** (`build.rs`) và
//! hardcode số endpoint trong ELF của chính chúng (`init/procsrv_user.rs:29`, `init/shell_user.rs:45`);
//! kernel dựng cspace phải khớp **từng slot** thì `NBSend`/`NBRecv` mới tới đúng đích. Trước
//! KT-77b bảng slot đó chỉ nằm trong `proc_demo.rs` (ảnh test) nên ảnh sản phẩm phải chép lại —
//! hai nguồn dễ lệch. Tệp này là **một** nguồn cho phía kernel.
//!
//! Chương trình U-mode vẫn giữ bản sao hằng số (chúng không link crate kernel): ràng buộc "khớp
//! bảng" được kiểm bằng **máy** ở `v2/tools/check-boot-abi.py` (`KT-404c`) — so số của bản sao
//! U-mode với `proc_abi.rs` — không phải bằng lời. (Ghi chú cũ dẫn
//! `JOURNAL/kt77b-harness-scan.sh` §slot; tệp đó **không** có mục `slot`, phát hiện của `KT-416b`
//! `review/agent0/GOI-ABI-KIEN-TRUC.md` §B.1 #8.)
//!
//! **`KT-424`** — **12 hằng endpoint legacy đã xoá** khỏi tệp này (`D2-274` R4, chốt đại tu
//! `KT-424`). Chúng không còn là hợp đồng kernel ↔ userland; bố cục cspace chung nay nằm ở **một**
//! bảng tên có biên [`ns_layout::ROWS`] (`init/ns_layout.rs`, khuôn `NameTable` của `vifast-namesrv`)
//! mà kernel **và** mọi chương trình U-mode `#[path]`-include **cùng** tệp ⇒ không còn bản sao để
//! trôi, và mã nguồn tra cứu theo **tên** ([`ep::PROC`]) thay vì viết số.
//!
//! Ở tệp này chỉ còn **hằng bố cục boot** (`boot_abi = 3`, `BootCapLayout`): [`TCB_SLOT_SELF`],
//! [`SLOT_CSPACE`], [`NS_EP`] và 5 ô `35..=39`; cùng các nhãn message [`PS_REQ`]/[`EXEC_BEGIN`]…
//!
//! Không logic, không `unsafe`, không cấp phát (R1/R5 không áp dụng; tệp chỉ khai báo hằng).

// Mỗi ảnh dùng một tập con (ảnh test dùng `SLOT_CHILD`/`EV_*`, ảnh sản phẩm không) —
// hằng ở đây là **hợp đồng** giữa kernel và chương trình U-mode, không phải code chết.
#![allow(dead_code)]

/// Ô chương trình U-mode trong `user::MAX_PROCS` (bảng dải VA per-slot, KT-65).
pub const SLOT_PROCSRV: usize = 0;
/// Ô của shell.
pub const SLOT_SHELL: usize = 1;
/// Ô của tiến trình con (chỉ ảnh test `ktest-proc` nạp; ảnh sản phẩm giữ ô trống).
pub const SLOT_CHILD: usize = 2;

// ---------------------------------------------------------------------------------------------
// **`KT-424`** (`D2-274` R4) — **bảng tên → ô cspace** của ảnh: một nguồn duy nhất, dùng chung với
// mọi chương trình U-mode (`#[path]`-include đúng tệp, khuôn `init/ring_common.rs`). Tệp bảng là
// `init/ns_layout.rs`; ở đây chỉ **re-export** module [`ep`] để mã kernel viết `ep::PROC` thay cho
// hằng số chép tay. `v2/tools/check-boot-abi.py` đọc `ns_layout::ROWS` và bắt mọi `const endpoint`
// mọc lại (luật "0 hardcode").
// ---------------------------------------------------------------------------------------------

pub use vifast_plat_common::ns_layout::ep;

/// Slot giữ cap `CNode` của chính cspace (shell/procsrv không dùng; bố cục cố định).
pub const SLOT_CSPACE: usize = 20;

/// Slot cap TCB của các tác vụ kernel dựng (theo thứ tự ảnh: procsrv, shell, …).
pub const TCB_SLOTS: [usize; 5] = [10, 11, 12, 13, 14];
/// Slot cap `SchedContext` tương ứng [`TCB_SLOTS`].
pub const SC_SLOTS: [usize; 5] = [30, 31, 32, 33, 34];

// ---------------------------------------------------------------------------------------------
// **KT-420b** — ba hằng **còn thuộc bố cục boot** (`BootCapLayout` v2, `boot_abi = 2`, 6 B):
// `self_tcb` / `self_cspace` / `ns_ep`. Mỗi tiến trình nhận cap **của chính nó** + một endpoint
// tra cứu tên; bố cục **độc lập ảnh** nên không còn `[boot_caps.proc*]`/2 profile.
// ---------------------------------------------------------------------------------------------

/// **KT-420b** — slot cap TCB của **chính** tác vụ trong cspace do kernel dựng: phần tử đầu tiên
/// của [`TCB_SLOTS`]. Đây là `BootCapLayout.self_tcb` (`spec/abi.toml [boot_caps.self]`).
pub const TCB_SLOT_SELF: usize = 10;

/// **KT-420b** — slot cap `Endpoint` của **namesrv** (dịch vụ định danh endpoint, `KT-420`):
/// mỗi tiến trình tra cứu endpoint của dịch vụ khác theo **tên** thay vì 17 hằng hằng endpoint
/// hardcode. Đây là `BootCapLayout.ns_ep`. Ô 28 là ô trống sau bố cục cũ (0..27 đã dùng; ô 19 để
/// dành), không đụng slot nào khác.
pub const NS_EP: usize = 28;

/// **`KT-474c`** (`D2-327`, nối tiếp `KT-474b`) — ô cap `Notification` của **shell** trong cspace
/// gốc (`proc_rt::build_rig` cấp, chỉ ảnh `profile-general`): kernel `notification_signal` khi
/// UART RX đẩy byte vào ring, shell `Recv` chờ **ngắt thật** thay vì `ring.recv` + `Yield`.
/// Ô **44** — sau ô nháp `40..=42` của driver và `NETSRV_NTFN_SLOT = 43` (cnode **riêng** của
/// netsrv, không đụng cspace này); `35..39` là 5 cap hạ tầng `BootCapLayout` v3.
pub const SHELL_NTFN_SLOT: usize = 44;

// ---------------------------------------------------------------------------------------------
// **`KT-420e`** (`D2-274` §2) — **năm** cap hạ tầng nối tiếp `ns_ep` trong `BootCapLayout` **v3**
// (`boot_abi = 3`), đúng thứ tự `gen.py` `BOOT_CAPS_SELF_ORDER` ⇒ ô `35..39` liên tiếp, 0 đè lên
// bố cục cũ (cao nhất trước đó là `SC_SLOTS[4] = 34`). Chúng là cap **boot** nên cả 5 phải nằm
// trong `BootCapLayout` (tripwire `boot_abi` 3 → 4 nếu cần ô thứ 9):
//
// | hằng | ô | cap | ai cấp |
// |---|---:|---|---|
// | [`SELF_VSPACE`] | 35 | `VSpace` của chính tác vụ | cap đã có của loader (`LoadedInit::vspace`) |
// | [`RAM_UNTYPED_SLOT`] | 36 | `Untyped` RAM độc lập | `add_vm_untyped` — khe Untyped **6** |
// | [`IRQ_CTRL_SLOT`] | 37 | `IrqControl` | `add_kernel_object(IrqControl)` (`KT-419`) |
// | [`PCI_ECAM_SLOT`] | 38 | `Frame` 2 MiB ECAM | `add_boot_frame(ECAM_BASE, 21)` |
// | [`PCI_MMIO_SLOT`] | 39 | `Untyped` **Device** cửa sổ MMIO | `add_vm_untyped` — khe Untyped **5** |
//
// Ảnh/nền tảng **không** có cap nào trong 5 ô này (app thường `u1a`/`shell`; `a64`/`x64` — cap
// thật thuộc `KT-420f`) ⇒ ô đó = [`BOOT_CAP_NONE`] (`0xFFFF`, sentinel vắng của
// `spec/abi.toml [boot_caps].none_cspace`): U-mode đọc `0xFFFF` là biết **không có** cap, không
// đoán và không thử `cap_at` trên ô rỗng.
// ---------------------------------------------------------------------------------------------

/// **`KT-726`** (`D2-362`) — ô cap `PowerControl` trong cspace gốc (**ô 52**): shell sản phẩm
/// gọi `Call(52, label = 3|4)` cho `shutdown`/`reboot`; kernel dựng object bằng
/// `Machine::add_kernel_object` và đặt cap vào ô này **một lần** (`proc_rt::build_rig`).
///
/// Vì sao ô **52**: bố cục cũ dùng `0..=14` (untyped/endpoint/TCB), `18/21/22/28/30..34`
/// (exec/mem/loop/ns/SC), `35..=39` (`BootCapLayout` v3 — `KT-420e`), `44` (Notification UART
/// `KT-474c`), `45/46/47/48` (net + `blk.vidl`) và `51` (Frame buffer `Q-3b`) ⇒ ô trống đầu
/// tiên sau dải đó là **52**; `cnode` gốc 64 ô nên còn dư tới 63.
pub const POWER_CTRL_SLOT: usize = 52;

/// **`KT-420e`** — ô cap `VSpace` của **chính** tác vụ (`BootCapLayout.self_vspace`, `MR0` của
/// `Frame.Map`/`Frame.Unmap`/`PageTable.Map`). Ô 35 trống (bố cục cũ dùng tới 34).
pub const SELF_VSPACE: usize = 35;
/// **`KT-420e`** — ô cap `Untyped` **RAM** độc lập của driver (nguồn `Untyped.Retype` cho
/// `Frame`/`PageTable`/`IOSpace`; `BootCapLayout.ram_untyped`). Khe Untyped **6** của
/// `vifast_core::vm::MAX_UNTYPEDS = 6` (`KT-419b`), **không** phải `U2` của kernel (cấp `U2` cho
/// driver = leo thang đặc quyền — `D2-274` Q2 bác PA b).
pub const RAM_UNTYPED_SLOT: usize = 36;
/// **`KT-420e`** — ô cap `IrqControl` (`BootCapLayout.irq_ctrl`): driver `GetLine`/`GetMsi` trên
/// **một** controller do kernel dựng bằng `add_kernel_object` (KHÔNG `Untyped.Retype` — chống
/// leo thang chiếm line, `D2-269` Q2).
pub const IRQ_CTRL_SLOT: usize = 37;
/// **`KT-420e`** — ô cap `Frame` 2 MiB của ECAM PCIe (`BootCapLayout.pci_ecam`,
/// `add_boot_frame(ECAM_BASE, 21)`): driver map Device RW rồi tự quét config space — 0 hằng PA
/// trong driver (`Frame.GetAddress` cho PA thật).
pub const PCI_ECAM_SLOT: usize = 38;
/// **`KT-420e`** — ô cap `Untyped` **Device** phủ cửa sổ PA MMIO PCI (`BootCapLayout.pci_mmio`,
/// `add_vm_untyped` khe **5**, `PCI_MMIO_WINDOW_BASE`): driver `Retype(Frame)` **tuần tự** theo
/// watermark PA (`D2-99(f)`) để map BAR — đủ cả BAR 12 MiB mà firmware `x64` đã gán.
pub const PCI_MMIO_SLOT: usize = 39;

/// **`KT-420e`** — sentinel "vắng" của một ô cap boot: `0xFFFF` (`= BootCapLayout::
/// BOOT_CAPS_NONE_CSPACE`), **không** phải `0` (`0` = `CS_SELF`, một ô cap thật). Bố cục boot **v3**
/// dùng nó cho ô `35..39` khi tiến trình không nhận cap đó (app thường, `a64`/`x64`).
pub const BOOT_CAP_NONE: usize = 0xFFFF;

/// **`KT-420e`** — **8 ô** của `BootCapLayout` **v3** đúng thứ tự `BOOT_CAPS_SELF_ORDER` của
/// `v2/tools/vifast-gen/gen.py` (`self_tcb, self_cspace, ns_ep, self_vspace, ram_untyped,
/// irq_ctrl, pci_ecam, pci_mmio`): một nguồn để kernel `put_cap` và U-mode đọc theo **chỉ số**
/// trường thay vì chép tay 8 hằng. **Số literal** (không phải tên hằng) là **có chủ ý**:
/// `check-boot-abi.py` đối chiếu mảng ↔ 8 hằng ở trên (`BOOT_SELF_SLOTS`) nên lệch một ô là ĐỎ —
/// bố cục boot là ABI, không được để hai cách đọc trôi khỏi nhau.
#[rustfmt::skip]
pub const BOOT_SELF_SLOTS: [usize; 8] = [10, 20, 28, 35, 36, 37, 38, 39];

/// `PS_REQ` — shell yêu cầu bảng TCB; kernel trả `PS_REPLY` (đọc từ `Machine`, không bảng tĩnh).
pub const PS_REQ: u64 = 0x602;
/// Reply của kernel cho [`PS_REQ`].
pub const PS_REPLY: u64 = 0x603;
/// Sự kiện: procsrv vừa nhận một `FaultKind::Exit`.
pub const EV_FAULT: u64 = 0x502;
/// Sự kiện: kết quả `wait(pid)`.
pub const EV_WAIT: u64 = 0x503;
/// Sự kiện: kết quả `kill(pid)` — kernel thi hành `Tcb.Suspend(Abort)`.
pub const EV_KILL: u64 = 0x504;
/// Sự kiện: procsrv đã chạy (`# proc: up`).
pub const EV_UP: u64 = 0x501;
/// Sự kiện: shell đã in bảng `ps` (evidence).
pub const EV_PS: u64 = 0x505;
/// Sự kiện: shell đã chạy `echo` (evidence).
pub const EV_ECHO: u64 = 0x506;
/// Sự kiện: shell đã chạy `help` (evidence).
pub const EV_HELP: u64 = 0x507;
/// Label message kernel chuyển tiếp `FaultKind::Exit{code}` sang procsrv (cầu nối arch, nợ ABI).
pub const FAULT_EXIT: u64 = 0x608;
/// **`KT-826`** (`DM-13`, 0-ABI) — `KILL_RESULT`: reply **nội bộ ảnh** của kernel cho
/// `EV_KILL(pid)` của `procsrv` trên `ep::FAULT` (`MR0 = pid`, `MR1 = code`: `0` đã kết liễu
/// đúng con `spawn`, `2` không có pid, `3` từ chối vì là dịch vụ lõi/không phải con `spawn`).
/// Cùng khuôn `FAULT_EXIT` (`0x608`): nhãn của ảnh, không thêm syscall/MR/`spec/` nào.
pub const KILL_RESULT: u64 = 0x609;

// ---------------------------------------------------------------------------------------------
// **`KT-422c`** — dịch vụ FS **đã rời kernel**: `proc_fs.rs` xoá cùng driver `virtio-blk` S-mode.
// `fs` (slot 7)/`FS_REQ`/`FS_REPLY`/`OP_*`/`ST_*` **không còn** ở bảng kernel ↔ userland: endpoint
// request/reply do **cnode riêng của `fs_qemu`** giữ (`proc_fs_srv::{ep::FS, ep::REPLY}` —
// hai cap **copy** từ cspace gốc), và shell U-mode trỏ thẳng slot 7/4 của cspace chính nó bằng
// hằng **image-internal** `ep::FS` (xem `v2/user/programs/shell.rs`). `SVC_NAMES` hạ **11 → 10**
// (`check-boot-abi.py`).
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// **KT-342 / KT-421c** — ảnh **sản phẩm** chạy **đồng thời** FS + `exec` (D2-233/D2-243).
// Không mở ABI mới: các đường đi trên `NB_SEND`/`NB_RECV`/`Call` + Endpoint đã có.
//
// **`KT-421c`** (Ratchet Sunset, `D2-271` mục 3) — **sáu** endpoint `net*` đã **xoá** cùng driver
// `virtio-net` của kernel: mạng chuyển hẳn sang `netsrv` U-mode (driver thật), endpoint cặp
// request/reply do **cnode riêng của netsrv** sở hữu (`proc_netsrv::{NETSRV_SLOT_REQ,NETSRV_SLOT_REPLY}`
// trong cspace riêng của tiến trình — không nằm trong bố cục cspace gốc). Hai label `NET_REQ`/
// `NET_REPLY` cũng đi theo đường cũ (client `socket.vidl` thật thuộc `KT-424b`).
// ---------------------------------------------------------------------------------------------

/// **KT-342** — label `Exec(path)` shell → kernel. **`KT-422c`**: không còn dùng (shell đọc ELF
/// qua FS U-mode rồi chuyển từng khối bằng `EXEC_BEGIN`/`EXEC_DATA`/`EXEC_END`); giữ giá trị để
/// bản sao U-mode cũ/ảnh test cũ không lệch số.
pub const EXEC_REQ: u64 = 0x620;
/// **`KT-422c`** — `EXEC_BEGIN`: `MR0 = size`, `MR1 = len | 7 byte đầu của path`, `MR2` = 8 byte
/// tiếp. Shell khai kích thước + đường dẫn (chỉ để in evidence) trước khi chuyển khối.
pub const EXEC_BEGIN: u64 = 0x622;
/// **`KT-422c`** — `EXEC_DATA`: `MR0 = n ≤ 24`, `MR1..MR3` = `n` byte ELF (cùng bố cục `OP_CAT`).
pub const EXEC_DATA: u64 = 0x623;
/// **`KT-422c`** — `EXEC_END`: hết ảnh; kernel kiểm `len == size` rồi `Tcb.Exec` (nguyên tử).
pub const EXEC_END: u64 = 0x624;
/// **`Q-4`** — `EXEC_ARGS`: đối số của ảnh sắp `exec` (argv/argc **không** đổi ABI).
/// `MR0 = argc (8 bit thấp) | (n ≤ 24 << 8)`, `MR1..MR3` = `n` byte chuỗi đối số đã chuẩn hoá
/// (`NUL` giữa các token). Gửi **0..n** message ngay sau `EXEC_BEGIN`, trước `EXEC_END`; kernel
/// ghép vào khối argv trong trang IPC buffer của ảnh mới rồi nạp `a0` = địa chỉ khối đó.
pub const EXEC_ARGS: u64 = 0x625;
/// **KT-342** — label reply lỗi `exec` kernel → shell (thành công thì ảnh shell bị thay).
pub const EXEC_REPLY: u64 = 0x621;

/// **`Q-12`** (`KT-731`) — `SPAWN_BEGIN`: mở một lượt **`spawn`** trên **cùng** endpoint
/// `ep::EXEC`, cùng bố cục dây với [`EXEC_BEGIN`] (`MR0 = size`, `MR1 = len | 7 byte đầu của
/// path`, `MR2` = 8 byte tiếp). Khác duy nhất ở **đích**: `EXEC_END` của lượt `spawn` tạo
/// **tiến trình mới** (VSpace/TCB/SC riêng) thay vì thay ảnh shell.
///
/// Vì sao **không** phải ABI mới: đây là **nhãn nội bộ ảnh** (cùng khuôn `EXEC_BEGIN/DATA/END`
/// của `KT-422c`/`Q-4`) — không thêm syscall, không thêm `MessageInfo`/MR, `spec/` **không** đổi.
/// Ba nhãn dữ liệu [`EXEC_DATA`]/[`EXEC_ARGS`]/[`EXEC_END`] được **tái dùng** nguyên vẹn.
pub const SPAWN_BEGIN: u64 = 0x626;
/// **`Q-12`** — reply của kernel cho một lượt `spawn`: `MR0 = err` (0 = thành công),
/// `MR1 = pid` (**ObjId** của TCB mới — cùng khoá `procsrv` dùng cho fault `Exit`/`wait`).
/// Khác `EXEC_REPLY`: `spawn` **luôn** trả lời (ảnh shell không bị thay nên phải có kết quả).
pub const SPAWN_REPLY: u64 = 0x627;

/// **KT-342** — ô chương trình `netsrv` U-mode của ảnh sản phẩm (`user::MAX_PROCS` = 6; ô 2
/// không dùng cho ảnh sản phẩm — ảnh test `ktest-proc` dùng `SLOT_CHILD`).
pub const SLOT_NETSRV: usize = 2;

// ---------------------------------------------------------------------------------------------
// **KT-345b** — `free` (`meminfo.vidl` 4C), `df` (`fsstat.vidl` 4C) và `loop` (D2-252).
// Cùng nguyên tắc KT-343/KT-342: **không** mở ABI syscall, không thêm method vào `abi.toml`;
// ba đường đi trên `NB_SEND`/`NB_RECV`/`Call` đã có.
// ---------------------------------------------------------------------------------------------

/// **KT-345b** — ô cap `Untyped` 4 KiB riêng cho `loop` (spawn/destroy, `Revoke` sau mỗi vòng).
pub const LOOP_ARENA: usize = 23;
/// **KT-345b** — hai ô nháp cho TCB/SchedContext của từng vòng `loop` (xoá sau mỗi vòng).
pub const LOOP_TCB_SLOT: usize = 24;
/// **KT-345b** — ô nháp `SchedContext` của từng vòng `loop`.
pub const LOOP_SC_SLOT: usize = 25;

/// **KT-345b** — label request `MemInfo(op)` shell → kernel (`meminfo.vidl`: 0 = `total`, 1 = `free`).
pub const MEM_REQ: u64 = 0x630;
/// **KT-345b** — label reply `MemInfo(value)` kernel → shell.
pub const MEM_REPLY: u64 = 0x631;
/// **KT-345b** — label request `Loop(n)` shell → kernel.
pub const LOOP_REQ: u64 = 0x634;
/// **KT-345b** — label reply `Loop(ok, before, after)` kernel → shell.
pub const LOOP_REPLY: u64 = 0x635;

/// **KT-345b** — `meminfo.total`: tổng byte bộ nhớ do object layer quản lý (mọi Untyped sống).
pub const MEM_TOTAL: u64 = 0;
/// **KT-345b** — `meminfo.free`: byte còn cấp được (tổng − watermark đã dùng).
pub const MEM_FREE: u64 = 1;
/// **KT-345b** — số vòng tối đa của `loop <n>` (chặn trên, cùng ngưỡng v1 `≤32`).
pub const LOOP_MAX: u64 = 32;
