// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`Q-12`** / **`KT-731`** — **`spawn(path, argv)`** trên ảnh **SẢN PHẨM** riscv64: tạo một
//! **tiến trình mới** (VSpace + `Tcb` + `SchedContext` riêng) và **giữ nguyên ảnh shell**.
//!
//! # Khác `exec` (`crate::proc_exec`) ở đúng ba điểm
//!
//! | | `exec` (`run`/`runfs`/`exec`) | `spawn` (`Q-12`) |
//! |---|---|---|
//! | đích của `EXEC_END` | `Tcb.Exec` **thay** ảnh shell | **nạp mới** vào ô bảng dải `3` |
//! | TCB/SC | giữ TCB của shell | **cặp mới** (`15`/`19`) — không mượn `T_VICTIM` |
//! | `argv[0]` | **không** có (argc = số đối số người dùng) | **= path** (kernel chèn) |
//!
//! Phần **không** đổi: stream dây (`EXEC_*`, `ARGV_BUF`), endpoint `ep::EXEC`, reply trên
//! `ep::REPLY`, và **0 thay đổi ABI** (`spec/` không đụng: hai nhãn nội bộ `SPAWN_BEGIN`/
//! `SPAWN_REPLY` là của ảnh, `MessageInfo`/MR giữ nguyên).
//!
//! # Vì sao `argv[0] = path` **chỉ** ở spawn
//!
//! Hợp đồng `argv` của ảnh `exec` đã có bằng chứng được neo (`product-riscv64.sh`:
//! `run /hello.elf a b` ⇒ `# hello: argv n=2 a=a b=b`, không đối số ⇒ `n=0`). Đổi cả `run` là
//! đổi **ngữ nghĩa đã đo** của `Q-4`; `spawn` là **đường mới** nên ở đây đặt `argv[0] = path`
//! đúng quy ước POSIX (`spawn /hello.elf a b` ⇒ `n=3 a=/hello.elf b=a c=b`) mà không chạm
//! đường cũ. Quyết định này do Lead chốt theo recon `agent/JOURNAL/recon-spawn.md` §3.
//!
//! # Ô bảng dải (slot) — **mượn ô 3**
//!
//! `user::MAX_PROCS = 6` và ảnh sản phẩm đã dùng **6/6** ô: `procsrv` 0, `shell` 1, `netsrv` 2,
//! **probe PCI 3**, `fs_qemu` 4, `namesrv` 5. Probe PCI nạp **trước** shell rồi `release()`
//! toàn bộ VSpace/trang của nó (`proc_boot`, `KT-420e`) ⇒ ô 3 **trống** khi shell chạy. `spawn`
//! dùng lại **đúng** ô đó (không nâng `MAX_PROCS` — nâng là đổi bố cục `.bss`/`VSPACE_SLOTS`,
//! cần Lead duyệt riêng). Bảng dải của ô được `loading_ranges().reset()` xoá ở mỗi lần nạp
//! ([`vifast_plat_riscv64::user::load_init_slot_with_stack`]) nên không còn dấu vết của probe.
//!
//! # Giới hạn có tên (nợ, không phải "đã xong")
//!
//! * **một** tiến trình con mỗi boot (ô 3 là tài nguyên đơn; spawn lặp cần cấp phát ô động);
//! * `ps` không liệt kê con (bảng `PS_REPLY` chỉ đọc 3 TCB kernel dựng) và `kill` chỉ treo
//!   `T_VICTIM` — `wait <pid>` **vẫn** đúng vì `procsrv` đếm `FaultKind::Exit` theo `pid`;
//! * fault U-mode của con trên ảnh **Mission** theo chính sách fatal cũ (chỉ ảnh
//!   `profile-general` đã bật pager) — con trong runner `spawn.sh` không fault.

// **`KT-826`** (`DM-13`) — trên `profile-general` đường `spawn` đi qua `proc_spawn_pool`; các
// mục Mission của tệp này (một ô VA 3 + `ERR_BUSY`) vẫn được biên dịch để dùng chung hằng/
// `place`/`reply_msg`/`exit_line`, nhưng `run`/`Made`/`evidence` không có người gọi ⇒ không
// biến chúng thành cảnh báo `dead_code` trong lượt clippy `product-general`.
#![cfg_attr(feature = "profile-general", allow(dead_code))]

use vifast_core::vm::ObjError;
use vifast_core::{CapId, KError, ObjId, ObjType, SlotRef};
use vifast_plat_riscv64::trap::{TrapFrame, REG_A0, REG_SP};
use vifast_plat_riscv64::user::{self, LoadError, USER_STACK_TOP};
use vifast_plat_riscv64::Riscv64Virt;

use crate::proc_abi::SPAWN_REPLY;
use crate::proc_exec;
use crate::proc_rt::Task;

/// Ô **bảng dải VA** của tiến trình con: ô của probe PCI đã `release()` trước shell (xem đầu tệp).
/// **Không** nâng `user::MAX_PROCS` (6/6 ô — bố cục `.bss` giữ nguyên).
pub const SLOT_SPAWN: usize = 3;

/// Ô cap `Tcb` **mới** của tiến trình con trong cnode gốc (`15` trống: bố cục dùng `0..=14`,
/// `18`, `20..=22`, `24..=25`, `28`, `30..=39`, `42/44`, `46..=52`).
pub const SPAWN_TCB_SLOT: usize = 15;
/// Ô cap `SchedContext` **mới** của tiến trình con (`19` trống — cùng bảng ô ở trên).
pub const SPAWN_SC_SLOT: usize = 19;

/// Số trang stack cấp cho tiến trình con — **1** như đường `exec` của `hello` (`KT-422c` đo
/// `u1a.elf` mới cần 8); mỗi trang là một ô `MAX_MAPPINGS` **dùng chung** của ảnh.
pub(crate) const SPAWN_STACK_PAGES: usize = 1;
/// Budget/preiod của `SchedContext` con — **cùng** giá trị `build_rig`/`KT-471` dùng (8 tick
/// 10 ms mỗi chu kỳ 1 s) để con `loop {}` bị cắt lượt như mọi tác vụ khác (không nới ngưỡng).
pub(crate) const SPAWN_BUDGET_TICKS: u64 = 8;
pub(crate) const SPAWN_PERIOD_NS: u64 = 1_000_000_000;
/// Ưu tiên/`max_priority` của TCB con — cùng `(5, 10)` của `build_rig`/bundle `exec`.
pub(crate) const SPAWN_PRIORITY: u8 = 5;
pub(crate) const SPAWN_MAX_PRIORITY: u8 = 10;

/// Mã lỗi có tên của đường `spawn` — **số** khớp `proc_exec::err_name` (một hợp đồng cho shell:
/// `3` = `TooLarge`/`Refused` (ảnh hỏng/hình dạng), `7` = `EmptyImage`, `8` = `BadPath`,
/// `9` = `NotEnoughMemory`, `10` = `BadArguments`).
///
/// `err=2` (`NotFound`) **không** sinh ở đây: đường dẫn đã được shell `OP_STAT` **trước** khi mở
/// stream, nên "không có tệp" là quyết định của shell (nó in `err=2`, cùng số với
/// `ExecError::NotFound` của `proc_exec`). Kernel nhận được stream nghĩa là tệp **đã** tồn tại.
pub(crate) const ERR_REFUSED: u64 = 3;
pub(crate) const ERR_EMPTY: u64 = 7;
pub(crate) const ERR_BAD_PATH: u64 = 8;
pub(crate) const ERR_NO_MEMORY: u64 = 9;
pub(crate) const ERR_ARGS: u64 = 10;
/// `Busy` (14, `spec/abi.toml [error]`) — **ô bảng dải 3 đã có một tiến trình con** (nợ "một
/// `spawn` mỗi boot": cấp ô động + thu hồi VSpace của con là việc của vòng sau).
pub(crate) const ERR_BUSY: u64 = 14;

/// Kết quả **thành công** của một lượt `spawn` — đủ để vòng chạy nhận tiến trình con + in
/// evidence (số đo đọc từ object layer/loader, không phải hằng).
pub struct Made {
    /// Tác vụ con (ô bảng dải [`SLOT_SPAWN`] + trapframe `{sp, a0, sepc}`) cho `proc_rt::turn`.
    pub task: Task,
    /// `ObjId` của TCB con = **`pid`** trả cho shell (`wait <pid>` dùng đúng khoá này).
    pub tcb_obj: ObjId,
    /// Số byte ELF đã nạp (từ stream của shell).
    pub bytes: usize,
    /// Entry point đọc từ ELF thật (`e_entry`).
    pub entry: u64,
    /// Cap `VSpace` mới (id object layer) — bằng chứng "VSpace **mới**", không phải của shell.
    pub vspace: u32,
    /// Đường dẫn đã nạp (để in evidence).
    pub path: [u8; proc_exec::MAX_PATH],
    /// Số byte có nghĩa của [`Self::path`].
    pub path_len: usize,
    /// Số đối số **tổng** trong khối argv (đã gồm `argv[0] = path`).
    pub argc: usize,
    /// Số trang đã map cho ảnh con (`LoadedInit::pages` — KHÔNG phải số byte).
    pub pages: usize,
    /// `true` ⇔ loader tự kiểm bất biến (`check_objmem`) sau khi nạp.
    pub check_ok: bool,
}

/// Kết quả một lượt `spawn`: `Ok` ⇒ đã trả `SPAWN_REPLY(pid)` và có tiến trình chạy được;
/// `Err(code)` ⇒ đã trả `SPAWN_REPLY(err)` (ảnh shell **nguyên vẹn**, không PANIC).
pub type Outcome = Result<Made, u64>;

/// Bước 2 của giao thức `SPAWN_*` — **ngoài** khoá `Machine` (loader + `obj_layer::retype` tự
/// lấy khoá; gọi trong `with_machine` = deadlock, bài học `KT-417k`).
///
/// Trả về [`Outcome`] **sau khi** đã trả lời shell trên `ep::REPLY` (`reply`): thành công thì
/// `SPAWN_REPLY(0, pid)`, lỗi thì `SPAWN_REPLY(code, 0)` — shell không bao giờ phải đoán.
///
/// `us` = ô cap `Untyped` (ô `0` của cnode gốc, cùng nguồn `Tcb.Exec`/bundle `KT-429` dùng),
/// `fault_ep` = `ep::FAULT` (để `procsrv` nhận `FaultKind::Exit` của con),
/// `ctl` = cap `SchedControl` (`ep::CTL`) cho `SchedContext` của con.
#[allow(clippy::too_many_arguments)]
pub fn run(
    bytes: usize,
    busy: bool,
    untyped: CapId,
    us: SlotRef,
    root: ObjId,
    cspace: SlotRef,
    fault_ep: SlotRef,
    ctl: SlotRef,
    tcb_k: ObjId,
    reply: SlotRef,
) -> Outcome {
    // Ô bảng dải `3` chỉ có **một** chỗ: `spawn` lần hai trong cùng boot bị từ chối **có tên**
    // thay vì ghi đè tiến trình con cũ (ghi đè = rò VSpace/Frame + con cũ không có lượt nào).
    if busy {
        return refuse(tcb_k, reply, ERR_BUSY);
    }
    let stream = proc_exec::stream();
    // Trần **hình dạng** (kernel tự kiểm lại: shell đã chặn trước bằng **cùng** hằng).
    if stream.path_len == 0 || stream.path_len > proc_exec::MAX_PATH {
        return refuse(tcb_k, reply, ERR_BAD_PATH);
    }
    if bytes == 0 {
        return refuse(tcb_k, reply, ERR_EMPTY);
    }
    if bytes > proc_exec::MAX_ELF_BYTES {
        return refuse(tcb_k, reply, ERR_REFUSED);
    }
    if stream.argc + 1 > proc_exec::ARGV_MAX_ARGS {
        return refuse(tcb_k, reply, ERR_ARGS);
    }
    // (1) Nạp ELF vào **ô bảng dải của tiến trình con** — VSpace + PageTable + Frame **mới**;
    //     không chạm VSpace/TCB của shell. Lỗi nạp ⇒ loader tự trả hết tài nguyên vừa cấp
    //     (`KT-74`), nên nhánh lỗi ở đây **không** rò object.
    let loaded = match proc_exec::with_elf(bytes, |elf| {
        user::load_init_slot_with_stack(elf, untyped, SLOT_SPAWN, SPAWN_STACK_PAGES)
    }) {
        Ok(loaded) => loaded,
        Err(error) => return refuse(tcb_k, reply, code_of(error)),
    };
    // Biên W^X/cờ của ảnh mới: cùng bộ kiểm mà `proc_boot` đòi cho ảnh boot (không nới).
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.flags_ok || !loaded.high_half_unmapped {
        loaded.release();
        return refuse(tcb_k, reply, ERR_REFUSED);
    }
    // (2) Khối argv **có `argv[0] = path`** trong trang IPC buffer của ảnh mới (qua physmap —
    //     không thêm mapping nào). Không dựng được ⇒ trả tài nguyên + lỗi có tên.
    let entry_arg = proc_exec::with_args(stream.args_len, |args| {
        proc_exec::write_spawn_argv(&loaded, &stream.path[..stream.path_len], stream.argc, args)
    });
    let Some(entry_arg) = entry_arg else {
        loaded.release();
        return refuse(tcb_k, reply, ERR_ARGS);
    };
    // (3) Cặp `Tcb` + `SchedContext` **mới** (ô 15/19): không mượn `T_VICTIM` (footprint cho
    //     phép — `MAX_TCBS = 64`, `MAX_SCHED_CONTEXTS = 32`) và **không** cần `Tcb.Exec`.
    let built = vifast_plat_riscv64::core_bridge::with_machine(|m| {
        configure(m, us, root, cspace, fault_ep, ctl)
    });
    let (tcb_obj, tcb_slot) = match built {
        Ok(pair) => pair,
        Err(error) => {
            loaded.release();
            return refuse(tcb_k, reply, code_of_kerror(error));
        }
    };
    // (4) Trapframe khởi đầu: `sp` = đỉnh stack user, `a0` = **con trỏ** tới khối argv,
    //     `sepc` = entry thật của ELF. `a1` = 0 (không `envp` — `Q-12` chốt `a1 = 0`, 0 đổi ABI).
    let mut tf = TrapFrame::zeroed();
    tf.x[REG_SP] = USER_STACK_TOP;
    tf.x[REG_A0] = entry_arg;
    tf.sepc = loaded.entry;
    let mut path = [0u8; proc_exec::MAX_PATH];
    path[..stream.path_len].copy_from_slice(&stream.path[..stream.path_len]);
    // Đọc **trước** khi `loaded` chuyển vào `Task` (Task sở hữu `LoadedInit` từ đây).
    let (entry, vspace, pages, check_ok) = (
        loaded.entry,
        loaded.vspace,
        loaded.pages.len(),
        loaded.check_ok,
    );
    let made = Made {
        task: Task::new(SLOT_SPAWN, loaded, tf),
        tcb_obj,
        bytes,
        entry,
        vspace,
        path,
        path_len: stream.path_len,
        argc: stream.argc + 1,
        pages,
        check_ok,
    };
    // (5) Trả `pid` cho shell — **sau** khi TCB `Ready` và trapframe xong: shell có thể `wait`
    //     ngay mà không đua với kernel.
    let _ = tcb_slot;
    reply_msg(tcb_k, reply, 0, u64::from(tcb_obj));
    Ok(made)
}

/// Dựng `Tcb` + `SchedContext` của tiến trình con **trong** khoá `Machine` (không chạm loader).
/// Giữ **đúng** thứ tự bắt buộc của `KT-473c`/`KT-429`: `configure` → `affinity` (mask online)
/// → `home` (hart **đang chạy**) → `affinity` (thu hẹp) → SC → `start_tcb`.
fn configure(
    m: &mut vifast_plat_riscv64::KernelMachine,
    us: SlotRef,
    root: ObjId,
    cspace: SlotRef,
    fault_ep: SlotRef,
    ctl: SlotRef,
) -> Result<(ObjId, SlotRef), KError> {
    let tcb_cap = m.retype(us, ObjType::Tcb, 0, 0)?;
    let tcb_obj = m.cap_obj(tcb_cap)?;
    place(m, root, SPAWN_TCB_SLOT, tcb_cap)?;
    let sc_cap = m.retype(us, ObjType::SchedContext, 0, 0)?;
    place(m, root, SPAWN_SC_SLOT, sc_cap)?;
    let tcb = SlotRef::new(root, SPAWN_TCB_SLOT);
    let sc = SlotRef::new(root, SPAWN_SC_SLOT);
    m.tcb_configure(tcb, Some(cspace))?;
    // `fault_ep` = `ep::FAULT`: `Exit(code)` của con đi đúng kênh `procsrv` dùng cho `wait`.
    m.tcb_set_fault_ep(tcb, fault_ep)?;
    let hart = vifast_plat_riscv64::smp::hart_index();
    let online = vifast_plat_riscv64::smp::online_mask();
    let all = if online != 0 { online } else { 1u64 << hart };
    m.tcb_set_affinity(tcb, all)?;
    m.tcb_set_home(tcb, hart as u16)?;
    m.tcb_set_affinity(tcb, 1u64 << hart)?;
    m.sched_control_configure(ctl, sc, SPAWN_BUDGET_TICKS, SPAWN_PERIOD_NS)?;
    m.set_sched_params(tcb, Some(sc))?;
    m.tcb_set_priority(tcb, SPAWN_PRIORITY, SPAWN_MAX_PRIORITY)?;
    m.start_tcb(tcb_obj)?;
    // Cap `Tcb` ở ô `TCB_SLOT_SELF` (10) của **cspace dùng chung** là của `procsrv` — con
    // `spawn.sh` chỉ dùng `DebugPutStr`/`Exit` (không cap), đúng hợp đồng tối thiểu (`Q-12`
    // KHÔNG mở cspace riêng cho con; đường `procsrv` typed là việc sau, xem nợ ở đầu tệp).
    Ok((tcb_obj, tcb))
}

/// Đặt cap vào ô, dọn cap cũ nếu ô bị chiếm (cùng khuôn `proc_exec::place_cap`, `KT-429`).
pub(crate) fn place(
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

/// Mã lỗi có tên của loader — cùng bảng số với `proc_exec::err_name` (shell in **một** dạng).
fn code_of(error: LoadError) -> u64 {
    match error {
        LoadError::Obj(ObjError::NotEnoughMemory) => ERR_NO_MEMORY,
        LoadError::Elf(_) => ERR_REFUSED,
        _ => ERR_REFUSED,
    }
}

/// Mã lỗi có tên của `Machine` khi dựng TCB/SC (hết object ⇒ `NotEnoughMemory`).
fn code_of_kerror(error: KError) -> u64 {
    match error {
        KError::NotEnoughMemory => ERR_NO_MEMORY,
        _ => ERR_REFUSED,
    }
}

/// Trả `SPAWN_REPLY(err, pid)` cho shell rồi trả `Err(code)` cho caller — **một** chỗ trả lời,
/// nên không nhánh nào trả hai lần (shell chờ đúng một message).
fn refuse(tcb_k: ObjId, reply: SlotRef, code: u64) -> Outcome {
    reply_msg(tcb_k, reply, code, 0);
    Err(code)
}

/// `NBSend(SPAWN_REPLY)` từ TCB kernel sang endpoint reply của shell (`ep::REPLY`, slot 4) — cùng
/// khuôn `proc_exec::reply_error` (một lượt khoá riêng, không lồng vào khoá của loader).
pub(crate) fn reply_msg(tcb_k: ObjId, reply: SlotRef, err: u64, pid: u64) {
    vifast_plat_riscv64::core_bridge::with_machine(|m| {
        let Ok(info) = vifast_core::MessageInfo::new(SPAWN_REPLY as u32, 0, false, 0, 2) else {
            return;
        };
        let Ok(message) = vifast_core::Message::new(info, &[err, pid]) else {
            return;
        };
        let _ = m.nb_send(tcb_k, reply, message);
    });
}

/// **`Q-12`** — dòng evidence của một lượt `spawn` **thành công**: `pid`/`tcb`/VSpace **mới**,
/// `a0` (địa chỉ khối argv), `argc` **tổng** (đã gồm `argv[0] = path`), số byte ELF, `check=1`
/// của loader. Số đo đọc từ object layer ngay **sau** khi nạp.
pub fn evidence(platform: &Riscv64Virt, made: &Made) {
    use core::fmt::Write;

    let shown = core::str::from_utf8(&made.path[..made.path_len]).unwrap_or("?");
    let counts = vifast_plat_riscv64::obj::layer().counts();
    let mut w = vifast_plat_common::PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product spawn: path={} pid={} tcb={} va_slot={} tcb_slot={} sc_slot={} bytes={} entry=0x{:x} vspace={} argv={} pages={} check={} objects={} caps={} mappings={}",
        shown,
        made.tcb_obj,
        made.tcb_obj,
        SLOT_SPAWN,
        SPAWN_TCB_SLOT,
        SPAWN_SC_SLOT,
        made.bytes,
        made.entry,
        made.vspace,
        made.argc,
        made.pages,
        made.check_ok as u8,
        counts.objects,
        counts.caps,
        counts.mappings
    );
}

/// **`Q-12`** — dòng evidence khi tiến trình con `Exit`/`Halt` (do vòng chạy in, **không** phải
/// `procsrv`): mã thoát là của **con**, không phải của shell.
pub fn exit_line(
    platform: &Riscv64Virt,
    tcb_obj: ObjId,
    stop: Option<vifast_plat_riscv64::user::Stop>,
) {
    use core::fmt::Write;

    let mut w = vifast_plat_common::PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product spawn exit: pid={} stop={} code={}",
        tcb_obj,
        crate::proc_rt::stop_name(stop),
        crate::proc_rt::stop_code(stop)
    );
}
