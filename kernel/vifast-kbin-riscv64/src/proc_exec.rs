// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-342 + KT-347** — `run <path>` trên ảnh **SẢN PHẨM** riscv64 (`product-exec`): **exec
//! kernel-mediated** (D2-96, cùng khuôn `KT-74`).
//!
//! # Vì sao exec là kernel-mediated mà không phải syscall
//!
//! `spec/abi.toml` đóng băng 16 syscall (`0..15`) và `[object].Tcb` **không** có method `Exec`
//! (D2-15/D2-74); luật vòng này cấm sửa `spec/` (D2-04). Quyết định *exec tiến trình nào sang
//! ảnh nào* là **policy** (D2-96) — kernel thi hành, shell chỉ gửi yêu cầu trên `Endpoint`
//! `ep::EXEC` bằng `NBSend` (đường IPC đã có, **không** mở ABI).
//!
//! # KT-347 — **đọc ELF từ FS** (đóng nợ KT-346 mục 1)
//!
//! Trước KT-347, `run` tra bảng ảnh **nhúng** (`static HELLO_ELF = include_bytes!(…)`, KT-342).
//! Nay:
//!
//! 1. runner host seed `/hello.elf` + `/u1a.elf` vào **đĩa** FS bằng `vifast-fsutil` (mkfs +
//!    put-file) **trước** khi QEMU boot;
//! 2. kernel đọc **cả tệp** từ `Fs` đã mount qua API [`crate::proc_fs::read_file`] vào buffer
//!    scratch (`Scratch<[u8; MAX_ELF_BYTES]>`, **không** trên stack — KT-73/75 đã đo tràn guard
//!    page 64 KiB với `Fs` 13 KiB; buffer 16 KiB cũng không được nằm trên khung gọi);
//! 3. [`vifast_plat_riscv64::exec::exec_bytes`] nạp chính các byte đó — **không** `include_bytes!`.
//!
//! Fail-closed: FS không sẵn sàng / tệp không có / tệp lớn hơn buffer ⇒ trả `EXEC_REPLY` với mã
//! có tên (shell in `# shell: run err=<n>`, không treo, ảnh cũ nguyên vẹn).
//!
//! # Bằng chứng (ảnh sản phẩm không có TAP — D2-08)
//!
//! Kernel in **một** dòng `# product exec: path=… src=fs bytes=… old_entry=… new_entry=…
//! frames=… objects=… caps=… check=1` (số đo từ `ExecReport`); ảnh đích in `RUN OK` +
//! `# hello: run ok` (hoặc `# u1a: rt done`) rồi `Exit(0)`.

use core::sync::atomic::{AtomicUsize, Ordering};

use vifast_core::vm::ObjError;
use vifast_core::{CapId, KError, ObjType};
use vifast_core::{ObjId, SlotRef};
use vifast_plat_riscv64::exec::{self, ExecError, ExecReport};
use vifast_plat_riscv64::static_slot::Scratch;
use vifast_plat_riscv64::trap::{TrapFrame, REG_A0, REG_SP};
use vifast_plat_riscv64::user::{LoadError, LoadedInit, USER_STACK_TOP};

use crate::proc_abi::ep;

use crate::proc_abi::SPAWN_BEGIN;
use crate::proc_abi::{EXEC_ARGS, EXEC_BEGIN, EXEC_DATA, EXEC_END, EXEC_REPLY, SLOT_CSPACE};

// ---------------------------------------------------------------------------------------------
// **`KT-428`** (`D2-283`) + **`KT-429`** (`D2-286`) — **bundle cap cho MỌI ảnh `exec`** (không
// còn gate theo đường dẫn): ảnh chạy được `thread::spawn` + client `fs.vidl` (buffer cap) thay vì
// fail-closed vì thiếu ô cap.
//
// Lý do phải làm ở `proc_exec` (không phải "cấp thêm cap boot"): `Tcb.Exec` **tạo VSpace mới**
// bằng loader (`exec_bytes_with_stack`), nên cap `VSpace` + trang IPC buffer + Frame dữ liệu chỉ
// tồn tại **sau** khi ảnh mới nạp xong. Bundle chỉ thêm cap/object **không thêm mapping mới**
// (`MAX_MAPPINGS` giữ 64): trang IPC buffer do loader đã map, Frame dữ liệu do ảnh tự
// `Frame.Map` khi cần (u1b-demo map một lần, 1 mapping).
//
// | ô root | cap | bên dùng |
// |---:|---|---|
// | 35 | `VSpace` của chính ảnh mới (`MR0` của `Frame.Map`) | `thread::spawn` (`vspace?`) + map buffer |
// | 49 | `Frame` 4 KiB **buffer dữ liệu** (chưa map; ảnh tự `Frame.Map` tại [`DATA_FRAME_VA`]) | buffer cap của `fs.vidl` (`read`/`write`) |
// | 50 | `Frame` 4 KiB **IPC buffer** (loader đã map tại `USER_IPC_BUFFER_VA`) | `Tcb.Configure(ipc_buffer?)` + send/receive window |
// | 42 | `Tcb` dự phòng (state `Ready`, cspace = root) | `thread::spawn` (cap `Tcb` cho luồng mới) |
// | 43 | **KHÔNG dùng** — `proc_nvme::SHARED_FRAME_SLOT` đã chiếm (`blk.vidl`) |  |
// | 44 | `SchedContext` dự phòng đã `Configure` | `Tcb` dự phòng |
//
// **`KT-429` — vì sao 40/41 → 49/50**: bản `KT-428` đặt IPC 40 / buffer 41. Tổng quát hoá cho
// **mọi** ảnh làm lộ xung đột **đo được**: `/nvmesrv.elf` (ảnh driver, chạy trong **root cnode**
// như mọi ảnh `exec`) dùng ô **40** = `SLOT_BAR_FRAME`, **41** = `SLOT_DMA_FRAME` cho
// `Retype(Frame, …)` của chính nó (`v2/user/nvmesrv/programs/nvmesrv.rs`) ⇒ bundle đặt Frame vào
// 40/41 làm `Retype` của driver trả `SlotOccupied` và `nvme.sh --fs` đỏ. Ô **42/44/49/50** không
// thuộc bố cục nào khác của ảnh `exec` (43 = Frame chia sẻ `blk.vidl`, 46/47/48 = ba Endpoint
// `blk.vidl`/`ns.vidl`), nên bundle dời sang đó — **không** nới hằng nào.
//
// **`KT-429` — exec lặp**: `Tcb.Exec` chỉ giải phóng VSpace + các trang **của ảnh cũ** (cap ở 35
// và IPC buffer ở 50 do đó tự trống lại), còn Frame buffer + `Tcb` + `SchedContext` là object
// **của bundle**, sống qua các lần `exec`. Vì vậy bundle **tái dùng** ba object đó khi ô đã có
// cap đúng loại (`reuse_buf`/`reuse_spare`), chỉ `delete` + cấp lại khi ô bị chiếm bởi cap lạ —
// nhờ vậy exec lặp **không** trả `SlotOccupied` và **không** rò object (số đo `objects` in ở
// dòng evidence `# product exec bundle:`).
// ---------------------------------------------------------------------------------------------

/// Ô cap `VSpace` của chính ảnh `exec` (đúng `BootCapLayout.self_vspace`, `BOOT_SELF_SLOTS[3]`).
pub const EXEC_VSPACE_SLOT: usize = 35;
/// Ô cap `Frame` **IPC buffer** (loader đã map tại `USER_IPC_BUFFER_VA`).
pub const EXEC_IPC_SLOT: usize = 50;
/// Ô cap `Frame` **buffer dữ liệu** (chưa map — ảnh tự map tại [`DATA_FRAME_VA`]).
pub const EXEC_BUF_SLOT: usize = 49;
/// Ô cap `Tcb` dự phòng cho `thread::spawn`.
pub const EXEC_TCB_SLOT: usize = 42;
/// Ô cap `SchedContext` dự phòng (đã `Configure` budget/period).
///
/// **Không** dùng ô `43`: `proc_nvme::SHARED_FRAME_SLOT` **đã** chiếm 43 (Frame chia sẻ
/// `blk.vidl`, cấp vào root cnode lúc rig FS dựng) — đo `SlotOccupied` 7 ở lần chạy đầu.
pub const EXEC_SC_SLOT: usize = 44;
/// VA ảnh PAL map buffer dữ liệu: 512 KiB trên trang IPC buffer, **dưới** guard stack
/// (`USER_STACK_GUARD_BOTTOM = 0x400f_f000`) nên không đè ảnh/stack (ảnh `exec` ≤ 63 KiB từ
/// `0x4000_0000` ⇒ hết dưới `0x4001_0000`; đo `KT-441`: ảnh 56 KiB hết ở `0x4000_d000`).
pub const DATA_FRAME_VA: u64 = 0x4008_0000;

/// Bước đang chạy của [`bundle_exec_caps`] — bằng chứng khi bundle lỗi (0 = chưa vào).
pub static BUNDLE_STEP: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// Đặt cap vào ô, **dọn cap cũ** nếu ô đã bị chiếm (`KT-429`: exec lặp / ô bị ảnh trước dùng).
///
/// `CNode.Delete` không finalise object (chỉ `Revoke`) — với ba object **của bundle** thì chúng
/// được **tái dùng** trước khi tới đây (xem [`bundle_exec_caps`]), nên đường `delete` chỉ dùng
/// cho cap **lạ** (không phải của bundle) hoặc khi object cũ đã chết theo ảnh trước.
fn place_cap(
    m: &mut vifast_plat_riscv64::KernelMachine,
    root: ObjId,
    slot: usize,
    cap: CapId,
) -> Result<(), KError> {
    match m.put_cap(root, slot, cap) {
        Ok(()) => Ok(()),
        Err(KError::SlotOccupied) => {
            m.delete(SlotRef::new(root, slot))?;
            m.put_cap(root, slot, cap)
        }
        Err(error) => Err(error),
    }
}

/// Cấp bundle cap cho ảnh vừa `exec` (xem bảng ở đầu khối). Chạy **sau** khi `exec` commit:
/// lỗi ở đây **không** làm hỏng ảnh đã nạp — trả `Err` để caller in lý do có tên.
///
/// `reuse_buf`/`reuse_spare` = ô đã có object **của bundle** từ lần `exec` trước (exec lặp):
/// giữ nguyên object, không `Retype` lại ⇒ **không** rò object/byte `Untyped` (xem đầu khối).
fn bundle_exec_caps(
    m: &mut vifast_plat_riscv64::KernelMachine,
    root: ObjId,
    tcb: SlotRef,
    cur: &LoadedInit,
    frame: Option<CapId>,
    reuse_buf: bool,
    reuse_spare: bool,
) -> Result<(), KError> {
    let ipc_va = vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA;
    let mut ipc_cap = None;
    let mut index = 0;
    while index < cur.pages.len() {
        if cur.pages.va(index) == ipc_va {
            ipc_cap = Some(cur.pages.cap(index));
        }
        index += 1;
    }
    let ipc_cap = ipc_cap.ok_or(KError::InvalidCapability)?;

    // (a) `VSpace` của chính ảnh mới — cap loader đã cấp, chỉ đặt vào ô 35.
    BUNDLE_STEP.store(1, core::sync::atomic::Ordering::Relaxed);
    place_cap(m, root, EXEC_VSPACE_SLOT, cur.vspace)?;
    // (b) `Frame` IPC buffer (loader đã map) + bind cho TCB đang chạy ảnh mới: từ đây
    //     `set_send_caps`/receive window của header được kernel đọc đúng.
    BUNDLE_STEP.store(2, core::sync::atomic::Ordering::Relaxed);
    place_cap(m, root, EXEC_IPC_SLOT, ipc_cap)?;
    BUNDLE_STEP.store(3, core::sync::atomic::Ordering::Relaxed);
    m.tcb_configure_with_ipc_buffer(
        tcb,
        Some(SlotRef::new(root, SLOT_CSPACE)),
        Some((SlotRef::new(root, EXEC_IPC_SLOT), ipc_va)),
    )?;

    // (c) `Frame` buffer dữ liệu 4 KiB — ảnh tự `Frame.Map` (1 mapping, xem đầu khối).
    //     `Frame` **phải** retype **ngoài** khoá `Machine` (`obj_layer::retype` tự lấy khoá;
    //     gọi trong `with_machine` = deadlock — đã đo), nên caller truyền cap đã retype vào.
    //     Exec lặp ⇒ ô 49 đã có Frame của bundle: **tái dùng** (`frame == None`).
    BUNDLE_STEP.store(4, core::sync::atomic::Ordering::Relaxed);
    if !reuse_buf {
        let frame = frame.ok_or(KError::NotEnoughMemory)?;
        place_cap(m, root, EXEC_BUF_SLOT, frame)?;
    }

    // (d) một cặp `Tcb` + `SchedContext` dự phòng cho `thread::spawn` (state `Ready`).
    //     Exec lặp ⇒ cặp cũ **tái dùng** (đã `Configure` + `start`): bỏ qua toàn bộ (d).
    if !reuse_spare {
        let tcb_cap = m.retype(SlotRef::new(root, 0), ObjType::Tcb, 0, 0)?;
        let tcb_obj = m.cap_obj(tcb_cap)?;
        BUNDLE_STEP.store(5, core::sync::atomic::Ordering::Relaxed);
        place_cap(m, root, EXEC_TCB_SLOT, tcb_cap)?;
        let sc_cap = m.retype(SlotRef::new(root, 0), ObjType::SchedContext, 0, 0)?;
        BUNDLE_STEP.store(6, core::sync::atomic::Ordering::Relaxed);
        place_cap(m, root, EXEC_SC_SLOT, sc_cap)?;
        let sched_tcb = SlotRef::new(root, EXEC_TCB_SLOT);
        let sched_sc = SlotRef::new(root, EXEC_SC_SLOT);
        BUNDLE_STEP.store(7, core::sync::atomic::Ordering::Relaxed);
        m.tcb_configure(sched_tcb, Some(SlotRef::new(root, SLOT_CSPACE)))?;
        // **`KT-473c`** — **thứ tự bắt buộc** trước `start_tcb`: `affinity` (mask online) rồi
        // `home` = hart **đang chạy** (`Tcb.Resume` của shell sẽ truyền `Running{hart}` của
        // caller — `KT-29` đòi `home == hart`; OpenSBI có thể chọn hart boot ≠ 0). Trước
        // `KT-473c` TCB dự phòng giữ `home = 0` ⇒ `Resume` từ hart ≠ 0 trả `IllegalOperation`
        // và `thread::spawn` hỏng im lặng (`# u1b: thread spawn kernel=err`).
        let spare_hart = vifast_plat_riscv64::smp::hart_index();
        let spare_online = vifast_plat_riscv64::smp::online_mask();
        let spare_affinity = if spare_online != 0 {
            spare_online
        } else {
            1u64 << spare_hart
        };
        m.tcb_set_affinity(sched_tcb, spare_affinity)?;
        m.tcb_set_home(sched_tcb, spare_hart as u16)?;
        // Thu hẹp còn đúng hart này (mask chứa `home` mới) — chặn `push_step` di trú TCB con
        // sang hart không có vòng lập lịch (`KT-473c`).
        m.tcb_set_affinity(sched_tcb, 1u64 << spare_hart)?;
        BUNDLE_STEP.store(8, core::sync::atomic::Ordering::Relaxed);
        // **`KT-471`** (`D2-321`) — budget **đếm theo tick ngắt timer** (không phải ns thô):
        // `8` tick × 10 ms = 80 ms CPU mỗi chu kỳ 1 s ⇒ tác vụ `loop {}` của **ảnh `exec`** bị cắt
        // lượt thật; `budget ≤ period` và `1` tick/lần giữ `tick_hart` không phụ thuộc wall clock.
        m.sched_control_configure(SlotRef::new(root, ep::CTL), sched_sc, 8, 1_000_000_000)?;
        BUNDLE_STEP.store(9, core::sync::atomic::Ordering::Relaxed);
        m.set_sched_params(sched_tcb, Some(sched_sc))?;
        BUNDLE_STEP.store(10, core::sync::atomic::Ordering::Relaxed);
        m.tcb_set_priority(sched_tcb, 5, 10)?;
        m.start_tcb(tcb_obj)?;
    }
    BUNDLE_STEP.store(11, core::sync::atomic::Ordering::Relaxed);
    Ok(())
}

/// Số byte đường dẫn tối đa mang trong **hai** MR word (8 + 8).
///
/// **`Q-12`** — `pub(crate)` để [`crate::proc_spawn`] dùng **cùng** trần (không chép số).
pub(crate) const MAX_PATH: usize = 16;
/// Cỡ tối đa của một ELF U-mode nạp qua `run` — chặn trên **fail-closed** (không cắt bớt).
///
/// **KT-401** (D2-252/D2-255): nâng 24 KiB → **40 KiB** sau khi mở biên trang ELF user riscv64
/// (`USER_STACK_TOP = 0x4010_0000`, `MAX_INIT_PAGES = 32`), đủ cho user ELF **> 24 KiB** —
/// gồm `shell.elf` hiện tại 32.928 B (bằng
/// chứng biên ở `KT-347`/`ktest.sh`: `# init load … guard=0x400f7000`); buffer nằm trong
/// `.bss` của kernel chứ **không** trên stack, xem đầu tệp. `Machine` đã ra `.corespace`
/// NOLOAD nên `.data+.bss` còn rất nhiều headroom dưới trần 262.144 B (đo ở cổng ngân sách).
///
/// **`KT-441`** (`D2-310`): nâng 40 KiB → **63 KiB** cho ảnh `exec` lớn hơn nữa. Vì sao 63 chứ
/// không 64: **tránh đúng biên 64 KiB** (biên dễ bị làm tròn bởi đoạn/`align` và là ranh giới
/// công bố); shell sản phẩm vẫn khai **ngưỡng công bố 64 KiB** (`shell::MAX_RUN_BYTES`) nên tệp
/// trong `(63, 64] KiB` do **kernel** từ chối `TooLarge` (3) — đúng ca âm của `exec-budget.sh`
/// (shell dừng ngay sau `EXEC_BEGIN`, không chuyển cả tệp vô ích). 63 KiB = 15,75 trang, vẫn
/// dưới `MAX_INIT_PAGES = 32` và dưới trần mapping đo được (24 ô cho ảnh mới). Đo `budget.sh
/// product` trước/sau: `.data+.bss` **85.064 B → 108.616 B** (trần 262.144 B, D2-72 Q5) —
/// buffer tăng đúng 23 KiB, còn dư 153.528 B.
pub const MAX_ELF_BYTES: usize = 63 * 1024;

/// **KT-401** — bằng chứng biên ngay lúc biên dịch: `proc_exec` phải nạp được user ELF
/// **lớn hơn 24 KiB** (yêu cầu D2-255); hạ giới hạn lại ⇒ lỗi biên dịch, không phải lỗi lúc chạy.
const _: () = assert!(
    MAX_ELF_BYTES > 24 * 1024,
    "KT-401: MAX_ELF_BYTES phải > 24 KiB (đã mở biên ELF user riscv64)"
);

/// **`KT-441`** — bằng chứng **ngân sách/biên** ngay lúc biên dịch (D2-310): buffer phải **rộng
/// hơn** mức cũ 40 KiB và **hẹp hơn** 64 KiB (mức 63 KiB đã đo `.data+.bss = 108.616 B`); đổi
/// nhầm về 40 KiB (thu hẹp) hoặc đúng 64 KiB (chạm biên) là đỏ ngay ở `cargo build`.
const _: () = assert!(
    MAX_ELF_BYTES > 40 * 1024 && MAX_ELF_BYTES < 64 * 1024,
    "KT-441: MAX_ELF_BYTES phải trong (40 KiB, 64 KiB) — 63 KiB là mức đã đo"
);

/// Buffer scratch đọc ELF từ FS — **tái dùng** (nhiều lượt `run` hỏng rồi thử lại).
static ELF_BUF: Scratch<[u8; MAX_ELF_BYTES]> = Scratch::new([0u8; MAX_ELF_BYTES]);

/// Đường IPC `run` shell → kernel: endpoint `ep::EXEC` + object của nó.
pub struct ExecRig {
    /// Slot `ep::EXEC` trong CNode gốc (kernel giữ).
    pub ep: SlotRef,
}

impl ExecRig {
    /// **`KT-892`** (`DM-21b`) — giá trị rỗng **const** để dựng `Rig::empty()` trong static
    /// (`Boot::empty()`); `build` ghi đè khi rig thật được dựng.
    pub(crate) const fn empty() -> Self {
        Self {
            ep: SlotRef::new(0, 0),
        }
    }
}

/// Dựng endpoint `ep::EXEC` (16 slot dùng chung cspace sản phẩm).
pub fn build(m: &mut vifast_plat_riscv64::KernelMachine, root: ObjId, us: SlotRef) -> ExecRig {
    let cap = m
        .retype(us, vifast_core::ObjType::Endpoint, 0, 0)
        .expect("KT-342: retype ep::EXEC");
    m.put_cap(root, ep::EXEC, cap)
        .expect("KT-342: put ep::EXEC");
    ExecRig {
        ep: SlotRef::new(root, ep::EXEC),
    }
}

/// Kết quả một lượt phục vụ `ep::EXEC`.
pub enum Outcome {
    /// Không có yêu cầu (endpoint rỗng) — vòng sau thử lại.
    Empty,
    /// Đã `exec` thành công: ảnh shell đã bị thay; `report` là số đo + đường dẫn nguồn.
    Executed(Executed),
    /// Từ chối/lỗi — kernel đã trả `EXEC_REPLY(EXEC_REPLY, err)` cho shell.
    Failed(u64),
    /// Lỗi IPC nội bộ (không phục vụ được).
    Error,
}

/// Số đo + đường dẫn của một lần `exec` thành công (dùng cho dòng evidence).
pub struct Executed {
    /// Số đo của loader (`ExecReport`: entry/vspace/frames/objects/caps).
    pub report: ExecReport,
    /// Đường dẫn **đã dùng** (copy ra khỏi message để in sau khi message bị thu hồi).
    pub path: [u8; MAX_PATH],
    /// Số byte đường dẫn có nghĩa trong [`Self::path`].
    pub path_len: u8,
    /// Số byte ELF đọc được từ FS (bằng chứng "đọc từ FS", không phải bảng nhúng).
    pub bytes: usize,
    /// **`KT-428`/`KT-429`** — `1` = bundle cap xong cho ảnh vừa `exec`; `2` = lỗi (mọi ảnh
    /// `exec` đều được bundle từ `KT-429`, nên `0` chỉ còn nghĩa "không chạy bundle").
    pub bundle: u8,
    /// Mã `[error]` của `KError` khi `bundle = 2` (`0` nếu không có lỗi).
    pub bundle_err: u8,
    /// Bước cuối cùng đã chạy của bundle (0 = chưa vào, 1..=11 xem `bundle_exec_caps`).
    pub bundle_step: u8,
}

/// Mã lỗi `EXEC_REPLY` (ổn định — shell in số, product script kiểm `err=[0-9]+`).
/// **`KT-441`**: `TooLarge` là **tệp > [`MAX_ELF_BYTES`]** (63 KiB) — shell vẫn gửi
/// `EXEC_BEGIN` khi tệp ≤ ngưỡng công bố 64 KiB, nên ca `(63, 64] KiB` tới được nhánh này.
const ERR_TOO_LARGE: u64 = 3;
const ERR_NO_FS: u64 = 4;
const ERR_READ: u64 = 6;
const ERR_EMPTY: u64 = 7;
const ERR_BAD_PATH: u64 = 8;
/// **`KT-433`** — ảnh vượt **ngân sách mapping thật** của `Tcb.Exec` (hết ô `MAX_MAPPINGS`, hết
/// bảng trang/Frame): trước đây rơi vào `ERR_TOO_LARGE` (3) nên **không phân biệt được** với
/// "tệp lớn hơn trần `run`" — hai nguyên nhân khác nhau, hai cách xử lý khác nhau. Mã riêng để
/// ca âm có **tên** (`names`: `NotEnoughMemory`) và để `# product exec: err=9` là bằng chứng đo.
const ERR_NO_MEMORY: u64 = 9;
/// **`Q-4`** — `EXEC_ARGS` sai dạng/vượt trần (`argc` quá `ARGV_MAX_ARGS`, chuỗi quá
/// `ARGV_MAX_BYTES`, hoặc message rỗng): shell **không** `exec` ảnh (không cắt im lặng đối số).
const ERR_ARGS: u64 = 10;
/// Giá trị `STREAM_ERR` khi lỗi đến từ `EXEC_ARGS` (1 = stream ELF hỏng, giữ nguyên nghĩa cũ).
const ARGV_ERR_FLAG: usize = 2;

/// Tên ổn định của mã lỗi `EXEC_REPLY` — **một** nguồn cho log/evidence (không đoán theo số).
pub const fn err_name(code: u64) -> &'static str {
    match code {
        ERR_TOO_LARGE => "TooLarge",
        ERR_NO_FS => "NoFs",
        ERR_READ => "ReadError",
        ERR_EMPTY => "EmptyImage",
        ERR_BAD_PATH => "BadPath",
        ERR_NO_MEMORY => "NotEnoughMemory",
        ERR_ARGS => "BadArguments",
        // **`KT-826`** (`DM-13`) — `proc_spawn_pool` trả 14 khi pool 4 ô đầy (`ERR_BUSY`).
        14 => "Busy",
        _ => "Refused",
    }
}

// ---------------------------------------------------------------------------------------------
// **`KT-422c`** — ELF đi qua **IPC** từ U-mode FS (`EXEC_BEGIN` → `EXEC_DATA`* → `EXEC_END`).
//
// Trước `KT-422c`, kernel đọc tệp từ `Fs` của chính nó (`proc_fs::read_file`). Driver + FS đã ra
// U-mode, nên đường đọc tệp duy nhất là **shell đọc qua FS server** rồi chuyển từng khối 24 B
// (3 MR word) cho kernel; kernel **không** còn `vifast-fs`/`File`/đĩa. Không mở ABI mới: vẫn là
// `NBSend` trên endpoint `ep::EXEC` đã có (label mới chỉ là **nội bộ ảnh**).
// ---------------------------------------------------------------------------------------------

/// Trần kích thước một ảnh `run` — bằng cỡ buffer scratch ([`MAX_ELF_BYTES`]).
static STREAM_LEN: AtomicUsize = AtomicUsize::new(0);
/// Kích thước shell **khai** ở `EXEC_BEGIN` (kiểm khớp ở `EXEC_END` — không cắt im lặng).
static STREAM_EXPECT: AtomicUsize = AtomicUsize::new(0);
/// Đường dẫn của lần `run` (MR của `EXEC_BEGIN`, ≤ [`MAX_PATH`]) — chỉ để in evidence.
static STREAM_PATH: Scratch<[u8; MAX_PATH]> = Scratch::new([0u8; MAX_PATH]);
/// Số byte có nghĩa của `STREAM_PATH` (ghi bởi `EXEC_BEGIN`).
static STREAM_PATH_LEN: AtomicUsize = AtomicUsize::new(0);
/// **`Q-4`** — số đối số shell khai ở `EXEC_ARGS` (0 = lần `exec` này không có đối số).
///
/// Vì sao **không** đổi ABI: đây là **nội bộ ảnh** (cùng khuôn `EXEC_BEGIN/DATA/END` của
/// `KT-422c`) — **không** thêm syscall, **không** thêm MR vào `Tcb.Exec`, `MessageInfo` giữ
/// nguyên 35 bit. `a0` của ảnh mới (opaque `entry_arg` một `u64`) **được dùng làm con trỏ** tới
/// khối argv trong trang IPC buffer — hợp đồng ghi ở `docs/guides/k1c-exec-mapping-budget.md`.
static ARGV_COUNT: AtomicUsize = AtomicUsize::new(0);
/// Số byte chuỗi đối số đã nhận (các token cách nhau bằng `NUL`) — `0` khi không có đối số.
static ARGV_LEN: AtomicUsize = AtomicUsize::new(0);
/// Buffer ghép chuỗi đối số (`ARGV_MAX_BYTES`, `.bss` — không trên stack).
static ARGV_BUF: Scratch<[u8; ARGV_MAX_BYTES]> = Scratch::new([0u8; ARGV_MAX_BYTES]);
/// **`Q-12`** (`KT-731`) — lượt stream hiện tại là **`spawn`** (`1`) hay **`exec`** (`0`).
///
/// `SPAWN_BEGIN` bật, `EXEC_BEGIN` tắt (mỗi lượt stream mở bằng đúng một trong hai ⇒ không có
/// trạng thái "nửa spawn nửa exec"). Quyết định **đích** của `EXEC_END`: `spawn` tạo tiến trình
/// mới ([`crate::proc_spawn`]), `exec` thay ảnh shell ([`run`]).
static STREAM_SPAWN: AtomicUsize = AtomicUsize::new(0);

/// **`Q-4`** — offset của **khối argv** trong trang IPC buffer (`USER_IPC_BUFFER_VA`).
///
/// Trang IPC buffer đã đóng băng tới **hết** vùng `configure` (`spec/abi.toml`
/// `[ipc_buffer]`): `0..80` header, `80..560` MR, `560..608` `extra_caps` (**đóng băng**),
/// `608..640` `configure` (`[TK]`). Khối argv đặt ngay **sau** vùng cuối cùng ấy:
/// `0x280` = `extra_caps_offset + extra_caps_words + configure_words` ⇒ **không** đụng một ô
/// nào của `spec/`, không đổi ngưỡng. Xem bố cục khối ở [`write_argv_block`].
const ARGV_OFFSET: usize = 0x280;
/// Trần số đối số (bảng con trỏ `argc` word) — shell chặn trước bằng **cùng** hằng.
///
/// **`Q-12`** — `pub(crate)` để [`crate::proc_spawn`] kiểm **cùng** trần (`+1` cho `argv[0]` của
/// `spawn`), không chép số thứ hai.
pub(crate) const ARGV_MAX_ARGS: usize = 8;
/// Trần số byte chuỗi đối số, tính cả `NUL` cuối mỗi token — bằng `MAX_LINE` của shell.
const ARGV_MAX_BYTES: usize = 0x40;
/// Kích thước tối đa của khối argv: `argc` + bảng con trỏ + chuỗi.
///
/// **`Q-12`** — cộng thêm **một** ô bảng và **một** chuỗi (`MAX_PATH` byte + `NUL`) cho
/// `argv[0] = path` của đường **`spawn`** (chỉ spawn chèn; `run/runfs/exec` giữ `argc` = số đối
/// số người dùng ⇒ hai kỳ vọng `n=2`/`n=0` của `product-riscv64.sh` không đổi). Đây **không**
/// phải nới ngưỡng cổng: hằng này chỉ dùng cho `const _` kiểm **khối argv + đầu trang IPC buffer
/// nằm trong một trang 0x1000** (dưới đây) — khối lớn nhất `0x321` vẫn còn cách biên trang.
const ARGV_BLOCK_BYTES: usize =
    8 + (ARGV_MAX_ARGS + 1) * 8 + ARGV_MAX_BYTES + MAX_PATH.saturating_add(1);
/// Khối argv + đầu trang IPC buffer phải nằm **trong** một trang `0x1000` (kiểm biên tĩnh).
const _: () = assert!(ARGV_OFFSET + ARGV_BLOCK_BYTES <= 0x1000);
/// Cờ lỗi giữa chừng (tràn/không khớp) — `EXEC_END` trả lỗi **có tên** thay vì exec nửa vời.
static STREAM_ERR: AtomicUsize = AtomicUsize::new(0);

/// Một khối `EXEC_DATA` chở tối đa 3 MR word = 24 B (bằng `OP_CAT` của giao thức FS).
const DATA_BYTES: usize = 24;

/// Kết quả một lượt [`poll`]: `Poll::Run` ⇒ cần [`run`] **ngoài** khoá.
///
/// **`Q-12`** — `Copy`: call-site đọc `Poll` **hai** lần (một lần để tách `Spawn`, một lần cho
/// đường `exec` cũ) mà không phải nhân bản mã; payload chỉ là `usize`.
#[derive(Clone, Copy)]
pub enum Poll {
    /// Không có gì để làm (đã ghép thêm byte, hoặc endpoint rỗng).
    Empty,
    /// Yêu cầu sai dạng/không phục vụ được: lỗi **đã** trả cho shell.
    Replied(u64),
    /// **KT-680** — biến thể `Error` cũ đã xoá: `poll` chưa bao giờ tạo nó (mọi lỗi IPC
    /// thành `Empty`/`Replied`); `Outcome::Error` của `run()` vẫn tồn tại cho đường exec thật.
    /// Ảnh đã đủ byte: cần `run` **ngoài** khoá.
    Run {
        /// Số byte ELF trong buffer scratch.
        bytes: usize,
    },
    /// **`Q-12`** — ảnh đã đủ byte cho một lượt **`spawn`** (mở bằng `SPAWN_BEGIN`): cần
    /// [`crate::proc_spawn::run`] **ngoài** khoá. Tách khỏi [`Poll::Run`] để call-site **không**
    /// phải đọc lại một cờ toàn cục (hai đích khác nhau, hai hàm khác nhau).
    Spawn {
        /// Số byte ELF trong buffer scratch.
        bytes: usize,
    },
}

/// Bước 1 — nhận **một** message của giao thức `EXEC_*` (chạy **trong** vùng găng, không `exec`).
///
/// Trả [`Poll::Run`] khi `EXEC_END` tới và ảnh đã đủ byte; **không** exec ở đây (exec tự lấy
/// khoá object layer/core ⇒ lồng khoá = deadlock, `KT-417k`).
pub fn poll(
    m: &mut vifast_plat_riscv64::KernelMachine,
    rig: &ExecRig,
    tcb_k: ObjId,
    reply: SlotRef,
) -> Poll {
    let request = match m.nb_recv(tcb_k, rig.ep) {
        Ok(Some(request)) => request,
        Ok(None) | Err(_) => return Poll::Empty,
    };
    let label = u64::from(request.info.label());
    let words = request.words();
    let head = words.first().copied().unwrap_or(0);
    match label {
        // **`Q-12`** — `SPAWN_BEGIN` **cùng** bố cục dây với `EXEC_BEGIN`; chỉ đích của `END`
        // khác (tiến trình mới vs thay ảnh shell). Cờ được đặt **ngay** ở đây để `EXEC_ARGS`/
        // `EXEC_END` của cùng lượt đọc đúng chế độ.
        EXEC_BEGIN | SPAWN_BEGIN => {
            STREAM_SPAWN.store(usize::from(label == SPAWN_BEGIN), Ordering::Release);
            STREAM_LEN.store(0, Ordering::Release);
            STREAM_ERR.store(0, Ordering::Release);
            // **`Q-4`** — mỗi lần `run` mới bắt đầu bằng **không** đối số (shell gửi `EXEC_ARGS`
            // ngay sau `EXEC_BEGIN` nếu có). Reset ở đây, không reset ở `EXEC_END`: `EXEC_END`
            // chạy **sau** các message đối số.
            ARGV_COUNT.store(0, Ordering::Release);
            ARGV_LEN.store(0, Ordering::Release);
            let size = head as usize;
            let path_len = ((words.get(1).copied().unwrap_or(0)) & 0xff) as usize;
            let mr1 = words.get(1).copied().unwrap_or(0) >> 8;
            let mr2 = words.get(2).copied().unwrap_or(0);
            if size == 0 {
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, ERR_EMPTY)));
            }
            if size > MAX_ELF_BYTES {
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, ERR_TOO_LARGE)));
            }
            if path_len == 0 || path_len > MAX_PATH || path_len > 16 {
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, ERR_BAD_PATH)));
            }
            let path = STREAM_PATH.borrow_mut();
            for (index, slot) in path.iter_mut().enumerate().take(path_len) {
                *slot = if index < 7 {
                    (mr1 >> (index * 8)) as u8
                } else {
                    (mr2 >> ((index - 7) * 8)) as u8
                };
            }
            STREAM_PATH_LEN.store(path_len, Ordering::Release);
            STREAM_EXPECT.store(size, Ordering::Release);
            Poll::Empty
        }
        EXEC_DATA => {
            let count = core::cmp::min((head & 0xff) as usize, DATA_BYTES);
            let len = STREAM_LEN.load(Ordering::Acquire);
            let expect = STREAM_EXPECT.load(Ordering::Acquire);
            if len.saturating_add(count) > expect || len.saturating_add(count) > MAX_ELF_BYTES {
                STREAM_ERR.store(1, Ordering::Release);
                return Poll::Empty;
            }
            let buf = ELF_BUF.borrow_mut();
            for (index, slot) in buf.iter_mut().skip(len).take(count).enumerate() {
                let word = words.get(1 + index / 8).copied().unwrap_or(0);
                *slot = (word >> ((index % 8) * 8)) as u8;
            }
            STREAM_LEN.store(len + count, Ordering::Release);
            Poll::Empty
        }
        // **`Q-4`** — đối số của ảnh sắp `exec`: ghép `NUL`-token vào buffer, **không** cấp phát,
        // **không** chạm ảnh hiện tại. Lỗi (quá trần/quá dài) ⇒ cờ + reply **có mã**; ảnh cũ
        // nguyên vẹn (`EXEC_END` cũng từ chối, không exec nửa vời).
        EXEC_ARGS => {
            let argc = (head & 0xff) as usize;
            let count = ((head >> 8) & 0xff) as usize;
            let len = ARGV_LEN.load(Ordering::Acquire);
            // **`Q-12`** — `spawn` chèn thêm `argv[0] = path` ở kernel ⇒ số đối số **người dùng**
            // tối đa là `ARGV_MAX_ARGS - 1` (tổng argc vẫn ≤ 8, đúng trần của khối/`hello`).
            // Lượt `exec` giữ nguyên trần 8 (0 đổi hành vi `run`).
            let limit = if STREAM_SPAWN.load(Ordering::Acquire) != 0 {
                ARGV_MAX_ARGS - 1
            } else {
                ARGV_MAX_ARGS
            };
            if count == 0
                || count > DATA_BYTES
                || argc == 0
                || argc > limit
                || len.saturating_add(count) > ARGV_MAX_BYTES
            {
                STREAM_ERR.store(ARGV_ERR_FLAG, Ordering::Release);
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, ERR_ARGS)));
            }
            let buf = ARGV_BUF.borrow_mut();
            for (index, slot) in buf.iter_mut().skip(len).take(count).enumerate() {
                let word = words.get(1 + index / 8).copied().unwrap_or(0);
                *slot = (word >> ((index % 8) * 8)) as u8;
            }
            ARGV_COUNT.store(argc, Ordering::Release);
            ARGV_LEN.store(len + count, Ordering::Release);
            Poll::Empty
        }
        EXEC_END => {
            let len = STREAM_LEN.load(Ordering::Acquire);
            let expect = STREAM_EXPECT.load(Ordering::Acquire);
            let err = STREAM_ERR.load(Ordering::Acquire);
            if err != 0 {
                // **`Q-4`** — lỗi đối số có **mã riêng** (không lẫn với stream hỏng).
                let code = if err == ARGV_ERR_FLAG {
                    ERR_ARGS
                } else {
                    ERR_READ
                };
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, code)));
            }
            if len != expect || len == 0 {
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, ERR_READ)));
            }
            // **`Q-12`** — cùng `END`, hai đích: `spawn` ⇒ tiến trình mới (`proc_spawn`),
            // `exec` ⇒ thay ảnh shell (`run`). Kernel **không** tự chọn thay shell.
            if STREAM_SPAWN.load(Ordering::Acquire) != 0 {
                return Poll::Spawn { bytes: len };
            }
            Poll::Run { bytes: len }
        }
        _ => Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, 15))),
    }
}

fn code_or_zero(outcome: Outcome) -> u64 {
    match outcome {
        Outcome::Failed(code) => code,
        _ => 0,
    }
}

/// **`Q-4`** — dựng **khối argv** trong trang IPC buffer của ảnh **vừa** `exec`; trả `a0` cho
/// ảnh mới (`None` ⇒ không dựng được, `a0` giữ 0).
///
/// Bố cục (địa chỉ **tuyệt đối** trong VSpace của ảnh; cùng trang IPC buffer của nó):
///
/// ```text
/// a0 ─► +0x000 : argc (u64)                  // số đối số, 0 = không đối số
///       +0x008 : argv[0] (u64 = VA chuỗi)    // bảng con trỏ, argc word
///       +…     : argv[argc-1]
///       +…     : chuỗi của từng token, mỗi token một NUL
/// ```
///
/// Trang IPC buffer do loader cấp **sau** khi `exec` commit (nó nằm trong `cur.pages`), nên khối
/// được ghi qua **physmap** từ PA của `Frame` — **không** thêm mapping nào vào VSpace/ngân sách
/// `MAX_MAPPINGS`, **không** cần ảnh tự gọi syscall nào để lấy đối số.
fn write_argv_block(cur: &LoadedInit, argc: usize, bytes: usize) -> Option<u64> {
    let buf = ARGV_BUF.borrow_mut();
    write_argv_block_with(cur, None, argc, &buf[..bytes])
}

/// **`Q-12`** — như [`write_argv_block`] nhưng có **tiền tố** `argv[0]` (đường dẫn của lượt
/// `spawn`): khối là `{argc + 1, path, args…}`. `prefix = None` ⇒ đúng hành vi `Q-4` cũ (`exec`).
///
/// `args` là chuỗi `NUL`-token **đã chuẩn hoá** (do shell gửi qua `EXEC_ARGS`); `prefix` là byte
/// đường dẫn **không** kèm `NUL` (hàm tự thêm). Tổng kích thước khối ≤ [`ARGV_BLOCK_BYTES`] —
/// biên tĩnh đã kiểm ở hằng đó, nên ở đây chỉ cần từ chối **hình dạng** (không đủ `argc` token).
fn write_argv_block_with(
    cur: &LoadedInit,
    prefix: Option<&[u8]>,
    argc: usize,
    args: &[u8],
) -> Option<u64> {
    use vifast_core::vm::PhysMem;

    // (1) `Frame` IPC buffer của ảnh mới: VA cố định, cap do loader ghi vào `cur.pages`.
    let ipc_va = vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA;
    let mut ipc_cap = None;
    let mut index = 0;
    while index < cur.pages.len() {
        if cur.pages.va(index) == ipc_va {
            ipc_cap = Some(cur.pages.cap(index));
        }
        index += 1;
    }
    let cap = ipc_cap?;
    // (2) PA của `Frame` — đọc **ngoài** mọi vùng găng khác (một lượt khoá riêng, không lồng).
    let pa = vifast_plat_riscv64::core_bridge::with_machine(|m| {
        let obj = m.cap_obj(cap).ok()?;
        m.frame_by_obj(obj).ok().map(|(pa, _bits)| pa)
    })?;
    // (3) Ghi: chuỗi trước, bảng con trỏ sau, `argc` cuối — thứ tự không quan trọng vì ảnh chỉ
    //     chạy **sau** khi hàm này trả về (một hart, không có người đọc đồng thời).
    //
    // **`Q-12`** — `total` = số ô bảng (**kể cả** `argv[0] = path`), `prefix_len` = độ dài chuỗi
    // tiền tố **kèm** `NUL`. Không có tiền tố ⇒ `total == argc`, `prefix_len == 0` (đường `exec`
    // cũ, 0 đổi byte trong trang IPC buffer).
    let prefix_len = prefix.map_or(0, |path| path.len() + 1);
    let total = argc + usize::from(prefix.is_some());
    let base_va = ipc_va + ARGV_OFFSET as u64;
    let table_pa = pa + ARGV_OFFSET as u64 + 8;
    let strings_pa = table_pa + (total as u64) * 8;
    let mut mem = vifast_plat_riscv64::obj::PhysmapMem;
    if let Some(path) = prefix {
        let mut off = 0usize;
        while off < prefix_len {
            let take = core::cmp::min(8, prefix_len - off);
            let mut word = [0u8; 8];
            for (index_in_word, slot) in word.iter_mut().enumerate().take(take) {
                *slot = path.get(off + index_in_word).copied().unwrap_or(0);
            }
            if !mem.write_u64(strings_pa + off as u64, u64::from_le_bytes(word)) {
                return None;
            }
            off += take;
        }
    }
    let args_pa = strings_pa + prefix_len as u64;
    let mut off = 0usize;
    while off < args.len() {
        let take = core::cmp::min(8, args.len() - off);
        let mut word = [0u8; 8];
        word[..take].copy_from_slice(&args[off..off + take]);
        if !mem.write_u64(args_pa + off as u64, u64::from_le_bytes(word)) {
            return None;
        }
        off += take;
    }
    if prefix.is_some() && !mem.write_u64(table_pa, base_va + 8 + (total as u64) * 8) {
        // (Đường dẫn nằm **đầu** vùng chuỗi; bảng chỉ trỏ tới `base_va + 8 + total*8`.)
        return None;
    }
    let mut start = 0usize;
    let mut arg = 0usize;
    let table_arg_base = usize::from(prefix.is_some());
    while arg < argc && start < args.len() {
        if !mem.write_u64(
            table_pa + ((table_arg_base + arg) as u64) * 8,
            base_va + 8 + (total as u64) * 8 + prefix_len as u64 + start as u64,
        ) {
            return None;
        }
        while start < args.len() && args[start] != 0 {
            start += 1;
        }
        // Bỏ `NUL` kết thúc token; buffer do shell chuẩn hoá nên token cuối **luôn** có `NUL`.
        start += 1;
        arg += 1;
    }
    if arg != argc {
        return None;
    }
    if !mem.write_u64(pa + ARGV_OFFSET as u64, total as u64) {
        return None;
    }
    Some(base_va)
}

/// **`Q-12`** — trạng thái của lượt stream **vừa** `EXEC_END` (chỉ đường `spawn` đọc: `exec` dùng
/// trực tiếp `STREAM_PATH`/`ARGV_*` trong tệp này, không qua bản sao).
pub(crate) struct Stream {
    /// Đường dẫn (MR của `SPAWN_BEGIN`), đệm 0.
    pub path: [u8; MAX_PATH],
    /// Số byte có nghĩa trong [`Self::path`].
    pub path_len: usize,
    /// Số đối số **người dùng** đã nhận (`EXEC_ARGS`).
    pub argc: usize,
    /// Số byte chuỗi đối số trong [`with_args`].
    pub args_len: usize,
}

/// **`Q-12`** — bản sao trạng thái stream cho [`crate::proc_spawn`] (một lượt, ngay sau `END`).
pub(crate) fn stream() -> Stream {
    let mut path = [0u8; MAX_PATH];
    let path_len = STREAM_PATH_LEN.load(Ordering::Acquire).min(MAX_PATH);
    path[..path_len].copy_from_slice(&STREAM_PATH.borrow_mut()[..path_len]);
    Stream {
        path,
        path_len,
        argc: ARGV_COUNT.load(Ordering::Acquire),
        args_len: ARGV_LEN.load(Ordering::Acquire),
    }
}

/// **`Q-12`** — chạy `f` trên **byte ELF** vừa nhận (buffer scratch của ảnh). Lượt `spawn` gọi
/// **một lần** ngay sau `END` — không cấp phát, không sao chép thêm (buffer 63 KiB nằm ở `.bss`).
pub(crate) fn with_elf<R>(bytes: usize, f: impl FnOnce(&[u8]) -> R) -> R {
    let buf = ELF_BUF.borrow_mut();
    f(&buf[..bytes.min(MAX_ELF_BYTES)])
}

/// **`Q-12`** — chạy `f` trên **chuỗi đối số** đã ghép (`NUL` giữa các token).
pub(crate) fn with_args<R>(len: usize, f: impl FnOnce(&[u8]) -> R) -> R {
    let buf = ARGV_BUF.borrow_mut();
    f(&buf[..len.min(ARGV_MAX_BYTES)])
}

/// **`Q-12`** — dựng khối argv **có** `argv[0] = path` cho tiến trình mới của `spawn`.
pub(crate) fn write_spawn_argv(
    cur: &LoadedInit,
    path: &[u8],
    argc: usize,
    args: &[u8],
) -> Option<u64> {
    write_argv_block_with(cur, Some(path), argc, args)
}

/// Bước 2 — **ngoài** vùng găng: `exec` ảnh trong buffer scratch (nguyên tử, hợp đồng `KT-74`),
/// cập nhật trapframe của lần chạy kế tiếp khi thành công.
#[allow(clippy::too_many_arguments)]
pub fn run(
    bytes: usize,
    cur: &mut LoadedInit,
    pid: usize,
    untyped: CapId,
    tcb: SlotRef,
    tf: &mut TrapFrame,
    tcb_k: ObjId,
    reply: SlotRef,
    root: ObjId,
) -> Outcome {
    #[cfg(feature = "product-fs")]
    let path_len = STREAM_PATH_LEN.load(Ordering::Acquire);
    // **`KT-425`** (`D2-280`) — **policy đường dẫn `/namesrv.elf`**: namesrv là **dịch vụ boot**
    // (một `NS_EP` duy nhất). Chạy nó **lần hai** bằng `run` sẽ chia message `register`/`lookup`
    // giữa hai server (đánh tráo dịch vụ ngoài mọi kiểm của `ns.vidl`) ⇒ **từ chối có tên**
    // (`EXEC_REPLY` mã 8 `ERR_BAD_PATH`), không nạp, shell giữ nguyên. Ảnh `product-exec` không
    // có namesrv nên nhánh này chỉ tồn tại khi `product-fs` (nơi namesrv được dựng).
    #[cfg(feature = "product-fs")]
    if crate::proc_namesrv::is_namesrv_path(&STREAM_PATH.borrow_mut()[..path_len]) {
        return reply_outside(tcb_k, reply, ERR_BAD_PATH);
    }
    let buf = ELF_BUF.borrow_mut();
    // **`KT-422c`** — ảnh `exec` con dùng **2 trang stack (8 KiB)**: 1 trang đủ cho `hello` nhưng
    // `u1a.elf` (rt + alloc + fmt) tràn (`scause=0xf` tại `0x400fdfb0`); 8 trang mặc định thì
    // vượt ngân sách mapping 64 (đo `mappings=59` + con 12 = 71).
    match exec::exec_bytes_with_stack(&buf[..bytes], cur, pid, untyped, tcb, 1) {
        Ok(report) => {
            // **`KT-423g`** (`D2-278`) — ảnh **driver** (`/nvmesrv.elf`) cần cap phần cứng
            // (`VSpace` của chính nó + `Untyped` RAM + `Frame` ECAM/BAR); ảnh `exec` thừa hưởng
            // CSpace của **shell** nên 5 ô đó là `0xFFFF` (đo `missing=5` — xem
            // `v2/user/nvmesrv/src/lib.rs`). Rig **cấp cap** là chính sách nền tảng (cùng khuôn
            // `proc_netsrv`/`proc_fs_srv`), **không** phải driver: chỉ **copy** cap của rig FS
            // sang cspace gốc. Đường dẫn khác (`/hello.elf`, `/u1a.elf`, …) **không** đổi hành vi.
            //
            // Không in evidence ở đây: ảnh vừa `exec` tự in `# nvme: caps …` từ **đo** của nó
            // (số đo kernel không thay thế được số đo của chính driver).
            let path_len = STREAM_PATH_LEN.load(Ordering::Acquire);
            if crate::proc_nvme::is_nvme_path(&STREAM_PATH.borrow_mut()[..path_len]) {
                let _ = vifast_plat_riscv64::core_bridge::with_machine(|m| {
                    crate::proc_nvme::lend(m, reply.cnode, cur.vspace)
                });
            }
            // **`KT-428`** (`D2-283`) + **`KT-429`** (`D2-286`) — bundle cap cho **mọi** ảnh
            // `exec` (không gate theo path): VSpace + IPC buffer + Frame buffer + 1 cặp TCB/SC.
            // Exec lặp: ba object của bundle được **tái dùng** (không `Retype` lại) ⇒ không
            // `SlotOccupied`, không rò object. Lỗi **không** làm hỏng ảnh đã nạp — ghi mã để
            // caller in dòng riêng.
            //
            // Ô đã có object của bundle chưa? Hỏi **ngoài** khoá `Machine` (một lượt khoá riêng,
            // không lồng): `Frame` buffer phải `Retype` trước `with_machine` (`obj_layer::retype`
            // tự lấy khoá). `None` cần nghĩa là "đã có, khỏi retype".
            let (reuse_buf, reuse_spare) = vifast_plat_riscv64::core_bridge::with_machine(|m| {
                (
                    m.cap_at(root, EXEC_BUF_SLOT).is_ok(),
                    m.cap_at(root, EXEC_TCB_SLOT).is_ok() && m.cap_at(root, EXEC_SC_SLOT).is_ok(),
                )
            });
            let frame = if reuse_buf {
                None
            } else {
                vifast_plat_riscv64::obj_layer::layer()
                    .retype(untyped, vifast_core::vm::ObjKind::Frame, 12)
                    .ok()
            };
            BUNDLE_STEP.store(0, core::sync::atomic::Ordering::Relaxed);
            let (bundle, bundle_err) = match vifast_plat_riscv64::core_bridge::with_machine(|m| {
                bundle_exec_caps(m, root, tcb, cur, frame, reuse_buf, reuse_spare)
            }) {
                Ok(()) => (1u8, 0u8),
                Err(error) => (2u8, error.id() as u8),
            };
            // **`Q-4`** — khối argv vào trang IPC buffer của ảnh **mới** rồi nạp `a0` (hợp đồng
            // `entry_arg` một `u64`: **con trỏ** tới khối, không phải "số đối số"). Không có lối
            // đọc nào khác: `a0 = 0` ⇔ khối không dựng được (ảnh phải chịu được `a0 = 0`).
            let argc = ARGV_COUNT.load(Ordering::Acquire);
            let argv_bytes = ARGV_LEN.load(Ordering::Acquire);
            let argv_va = write_argv_block(cur, argc, argv_bytes).unwrap_or(0);
            *tf = TrapFrame::zeroed();
            tf.x[REG_SP] = USER_STACK_TOP;
            tf.x[REG_A0] = argv_va;
            tf.sepc = report.new_entry;
            let mut shown = [0u8; MAX_PATH];
            let path = STREAM_PATH.borrow_mut();
            shown[..path_len].copy_from_slice(&path[..path_len]);
            Outcome::Executed(Executed {
                report,
                path: shown,
                path_len: path_len as u8,
                bytes,
                bundle,
                bundle_err,
                bundle_step: BUNDLE_STEP.load(core::sync::atomic::Ordering::Relaxed),
            })
        }
        Err(error) => {
            // **`KT-433`** — `NotEnoughMemory` của loader (hết ô mapping / bảng trang / Frame)
            // có mã **riêng** (9): ca âm "vượt trần thật" phải phân biệt được với "tệp quá lớn"
            // (3) — hai nguyên nhân khác nhau. Mọi lỗi nạp khác giữ nguyên mã 3.
            let code = match error {
                ExecError::NotFound => 2,
                ExecError::Load(LoadError::Obj(ObjError::NotEnoughMemory)) => ERR_NO_MEMORY,
                ExecError::Load(_) => ERR_TOO_LARGE,
            };
            reply_outside(tcb_k, reply, code)
        }
    }
}

/// Trả `EXEC_REPLY(err)` từ **ngoài** vùng găng (một lượt khoá riêng, không lồng).
fn reply_outside(tcb_k: ObjId, reply: SlotRef, code: u64) -> Outcome {
    vifast_plat_riscv64::core_bridge::with_machine(|m| reply_error(m, tcb_k, reply, code))
}

/// Trả `EXEC_REPLY(err)` cho shell trên endpoint reply của procsrv (`ep::REPLY`, slot 4) — shell
/// đang `NBRecv` chờ trong `cmd_run`.
fn reply_error(
    m: &mut vifast_plat_riscv64::KernelMachine,
    tcb_k: ObjId,
    reply: SlotRef,
    code: u64,
) -> Outcome {
    let info = match vifast_core::MessageInfo::new(EXEC_REPLY as u32, 0, false, 0, 1) {
        Ok(info) => info,
        Err(_) => return Outcome::Error,
    };
    let Ok(message) = vifast_core::Message::new(info, &[code]) else {
        return Outcome::Error;
    };
    let _ = m.nb_send(tcb_k, reply, message);
    Outcome::Failed(code)
}
