// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-826`** (`DM-13`, Chặng U2) — **pool ≥ 4 ô con của `spawn`** trên `profile-general`
//! (`product-general`/`product-smp`): nhiều tiến trình con **sống đồng thời**, **thu hồi sạch**
//! khi con thoát/bị giết (trả `VSpace`/`PageTable`/`Frame` + `Tcb`/`SchedContext` + slot), và
//! để lại bằng chứng đo được (`# product spawn pool:`, `# product spawn reap:`).
//!
//! # Vì sao pool chỉ bật ở `profile-general`
//!
//! Mission `product-all` giữ nguyên từng đường chạy/spawn cũ (`proc_spawn.rs`, một ô VA **3** +
//! cặp cap **15/19**, lần hai trả `ERR_BUSY=14`): pool không được biên dịch vào ảnh Mission
//! (module `#[cfg(all(profile-general, product-exec))]`), 0 đổi `.data/.bss/.corespace/.perhart`
//! của Mission. `MAX_PROCS` trên `profile-general` đã là **12** từ `KT-825` (`DM-02`), các ô
//! U-mode `0..=6` đã dùng (procsrv/shell/netsrv/probe/fs/namesrv/termsrv) ⇒ pool dùng **ô VA
//! 7, 8, 9, 10** (4 ô), đúng phần trống `7..11`.
//!
//! # Tài nguyên mỗi ô con (không nới hằng nào)
//!
//! | tài nguyên | nguồn | thu hồi |
//! |---|---|---|
//! | `VSpace` + `PageTable` + `Frame` (ảnh + stack 1 trang + IPC buffer) | loader `load_init_slot_with_stack` từ `U` VM 8 MiB sẵn có (`exec_untyped`) | `LoadedInit::release()` (unmap → revoke cap → hole allocator trả byte) |
//! | `Tcb` + `SchedContext` | `retype` từ **arena con 4 KiB/mỗi ô** tách từ cap Untyped **core** ô 0 (`size_bits=12`; `KT-826` không tạo VM Untyped mới: `counts.untypeds` giữ 6/6) | `Machine::revoke(root, Some(arena_slot))` — finalise TCB/SC, trả body + byte arena về 0 |
//! | cap `Tcb`/`SchedContext`/arena trong cnode gốc | ô `15/16/17/19` (TCB), `26/27/29/40` (SC), `54/55/56/57` (arena) — **trống** sau bố cục root hiện hành (`ns_layout::ROWS` + `proc_abi` + `proc_boot` + `proc_exec` + `proc_termsrv`) | `revoke` xoá cap con + trả ô; arena cap giữ (dùng lại cho lượt sau) |
//!
//! Pool khởi tạo **lười** ở lần `spawn` đầu (không đổi đường boot của ảnh không dùng `spawn`),
//! in **đường cơ sở** `objects/caps/mappings/vspaces/frames/page_tables/core_used`; mỗi lần
//! reap in lại đúng các số đó ⇒ runner so **bằng** (0 rò) và `check_objmem` = 1.
//!
//! # Vòng đời một con
//!
//! `spawn` chọn ô trống thấp nhất (đầy ⇒ `ERR_BUSY=14` có tên), nạp ELF, dựng `Tcb`/`SC` từ
//! arena của ô rồi `start_tcb`; `serve()` mỗi vòng chính chuyển **một lượt** cho từng con. Khi
//! con `Stop::Exit` (hoặc `Fault`/`Halt`) thì in dòng `# product spawn exit:` và chờ TCB về
//! `Inactive` rồi mới reap (**quan trọng**: `FaultKind::Exit` đi qua endpoint `ep::FAULT` tới
//! `procsrv`; reap TCB khi fault còn trong hàng sẽ giết object mà message còn trỏ tới). Con bị
//! giết từ `service()` (`EV_KILL` → `Machine::exit(tcb, KILL_EXIT_CODE=137)`) đi **đúng** đường
//! fault đó: `procsrv` ghi `wait` code `137`; pool thấy TCB `Inactive` rồi in exit + reap.
//!
//! Không `unsafe`, 0 cấp phát động, 0 dep mới; `McsLock` của `vifast-sync` giữ trạng thái pool
//! (một hart chạy vòng chính; `req` từ procsrv trên AP ở `product-smp` không chạm pool).

#![allow(clippy::too_many_arguments)]

use core::fmt::Write;

use vifast_core::{CapId, KError, Message, MessageInfo, ObjId, ObjType, SlotRef, TcbState};
use vifast_plat_common::PlatformWriter;
use vifast_plat_riscv64::arch_vm::KernelRootArchVm;
use vifast_plat_riscv64::trap::{TrapFrame, REG_A0, REG_SP};
use vifast_plat_riscv64::user::{self, LoadError, Stop, USER_STACK_TOP};
use vifast_plat_riscv64::{core_bridge, Riscv64Virt};
use vifast_sync::McsLock;

use crate::proc_abi::{ep, KILL_RESULT, SLOT_CSPACE};
use crate::proc_exec;
use crate::proc_rt::Task;

/// Số ô con của pool (≥ 4 theo `DM-13`). Bốn ô U-mode trống `7..=10` trên `MAX_PROCS = 12`
/// (`product-general` dùng `0..=6`; `product-smp` dùng `0,1,2,4,5` — probe ô 3 đã `release`).
pub const POOL: usize = 4;

/// Ô **bảng dải VA** mỗi con: `7, 8, 9, 10` — trống trên `profile-general` (xem đầu tệp).
pub const VA_SLOTS: [usize; POOL] = [7, 8, 9, 10];
/// Ô cap `Tcb` mỗi con trong cnode gốc: `15, 16, 17, 19` (trống; 18 = `ep::EXEC`).
pub const TCB_SLOTS: [usize; POOL] = [15, 16, 17, 19];
/// Ô cap `SchedContext` mỗi con: `26, 27, 29, 40` (trống trong bố cục root hiện hành).
pub const SC_SLOTS: [usize; POOL] = [26, 27, 29, 40];
/// Ô cap **arena con 4 KiB** mỗi ô con: `54, 55, 56, 57` (sau `POWER_CTRL_SLOT = 52`, ô 53
/// `TERM_EP_SHELL_SLOT` cũng đã dùng; `58..=63` còn trống).
pub const ARENA_SLOTS: [usize; POOL] = [54, 55, 56, 57];

/// Mã thoát mà `kill <pid>` ghi vào `Tcb.exit_code` (quy ước `128 + 9` = SIGKILL; shell/U-mode
/// thấy `wait <pid>` trả `137`). Hằng nội bộ ảnh, không phải ABI (`spec/` không đổi).
pub const KILL_EXIT_CODE: u64 = 137;
/// Mã thoát ghi cho con `Stop::Fault` (cùng quy ước `PAGER_FAULT_EXIT` của shell: `128 + 11`).
const FAULT_EXIT_CODE: u64 = 139;

/// Một ô con sống (hoặc đã `Exit` nhưng TCB còn `Inactive` chưa reap).
#[derive(Clone, Copy)]
struct Entry {
    task: Task,
    /// `ObjId` TCB của con = `pid` trả cho shell (`SPAWN_REPLY` MR1).
    tcb: ObjId,
    /// Ô bảng dải VA (`VA_SLOTS[i]`).
    va_slot: usize,
    tcb_slot: usize,
    sc_slot: usize,
    arena_slot: usize,
    /// `true` ⇔ đã in `# product spawn exit:` cho con này (đang chờ TCB `Inactive` rồi reap).
    notified: bool,
}

struct Pool {
    /// `false` ⇔ chưa tạo 4 arena con; `root`/`ready` đặt một lần ở lần `spawn` đầu.
    ready: bool,
    root: ObjId,
    entries: [Option<Entry>; POOL],
}

impl Pool {
    const fn new() -> Self {
        Self {
            ready: false,
            root: 0,
            entries: [None; POOL],
        }
    }
}

static POOL_RT: McsLock<Pool> = McsLock::new(Pool::new());

/// Kết quả một lượt `spawn` (đủ cho dòng evidence; `Task` đã nằm trong pool).
pub struct Spawned {
    pub pid: ObjId,
    pub bytes: usize,
    pub entry: u64,
    pub vspace: u32,
    pub path: [u8; proc_exec::MAX_PATH],
    pub path_len: usize,
    pub argc: usize,
    pub pages: usize,
    pub check_ok: bool,
    pub va_slot: usize,
    pub tcb_slot: usize,
    pub sc_slot: usize,
    pub pool_slot: usize,
}

/// `Ok` ⇒ đã trả `SPAWN_REPLY(0, pid)` và con nằm trong pool; `Err(code)` ⇒ đã trả
/// `SPAWN_REPLY(code, 0)` (shell nguyên vẹn, 0 PANIC).
pub type Outcome = Result<Spawned, u64>;

fn msg(label: u64, words: &[u64]) -> Message {
    let info = MessageInfo::new(label as u32, 0, false, 0, words.len() as u8)
        .expect("KT-826: MessageInfo");
    Message::new(info, words).expect("KT-826: Message")
}

/// Mã lỗi có tên của loader — dùng **cùng** bảng với [`crate::proc_spawn::run`].
fn code_of(error: LoadError) -> u64 {
    match error {
        LoadError::Obj(vifast_core::vm::ObjError::NotEnoughMemory) => {
            crate::proc_spawn::ERR_NO_MEMORY
        }
        _ => crate::proc_spawn::ERR_REFUSED,
    }
}

fn code_of_kerror(error: KError) -> u64 {
    match error {
        KError::NotEnoughMemory => crate::proc_spawn::ERR_NO_MEMORY,
        _ => crate::proc_spawn::ERR_REFUSED,
    }
}

/// **`KT-893`** — số cap sống **thuộc phạm vi spawn**: cap không nằm trong CNode nào (VSpace/
/// Frame của loader) hoặc nằm trong CNode gốc (TCB/SC của pool). Tổng `live_cap_count` toàn
/// cục không dùng làm thước đo rò của harness được: `termsrv` giữ cap `Frame` đệm của client
/// trong receive-window (CNode riêng, ô 13) suốt lúc `shell` chờ `get`; cap đó là hợp lệ và
/// được `CNode.Delete` khi request hoàn tất (bằng chứng `KT-893`), nên lúc reap có thể thấy
/// `caps` +1 ngoài phạm vi spawn.
fn spawn_scope_caps(root: ObjId) -> usize {
    core_bridge::with_machine(|m| {
        let mut n = 0usize;
        for c in m.cap_table() {
            if c.alive {
                let in_scope = match c.slot {
                    None => true,
                    Some(slot) => slot.cnode == root,
                };
                if in_scope {
                    n += 1;
                }
            }
        }
        n
    })
}

/// Tạo 4 arena con **4 KiB** (Untyped **core**, `size_bits=12`) từ cap Untyped ô 0 của ảnh — 0
/// VM Untyped mới (`counts.untypeds` vẫn 6/6). Trả `false` ⇒ đã in lý do có tên, không nửa đường.
fn init_pool(pool: &mut Pool, us: SlotRef, root: ObjId, untyped: CapId) -> bool {
    let built = core_bridge::with_machine(|m| -> Result<(), KError> {
        let mut index = 0usize;
        while index < POOL {
            let cap = m.retype(us, ObjType::Untyped, 12, 0)?;
            m.put_cap(root, ARENA_SLOTS[index], cap)?;
            index += 1;
        }
        Ok(())
    });
    if built.is_err() {
        let mut w = PlatformWriter(&Riscv64Virt);
        let _ = writeln!(
            w,
            "# product spawn pool: init=0 reason=arena arena_bytes=4096 slots={}",
            POOL
        );
        return false;
    }
    pool.ready = true;
    pool.root = root;
    let prime = prime_object_slots(untyped);
    let counts = vifast_plat_riscv64::obj::layer().counts();
    let spawn_caps = spawn_scope_caps(root);
    let core_used = core_bridge::with_machine(|m| m.total_used());
    let check = vifast_plat_riscv64::obj::layer().check_objmem().is_ok();
    let mut w = PlatformWriter(&Riscv64Virt);
    let _ = writeln!(
        w,
        "# product spawn pool: slots={} va=7,8,9,10 tcb_slots=15,16,17,19 sc_slots=26,27,29,40 arena_slots=54,55,56,57 prime={} objects={} caps={} spawn_caps={} mappings={} vspaces={} frames={} page_tables={} core_used={} check={}",
        POOL,
        prime,
        counts.objects,
        counts.caps,
        spawn_caps,
        counts.mappings,
        counts.vspaces,
        counts.frames,
        counts.page_tables,
        core_used,
        check as u8
    );
    true
}

/// Dựng `Tcb` + `SchedContext` của một con từ **arena riêng** (trong khoá `Machine`; 0 chạm
/// loader). Cùng thứ tự bắt buộc `KT-473c`/`KT-429`: configure → affinity → home → affinity → SC
/// → start.
fn configure(
    m: &mut vifast_plat_riscv64::KernelMachine,
    arena: SlotRef,
    root: ObjId,
    cspace: SlotRef,
    fault_ep: SlotRef,
    ctl: SlotRef,
    tcb_slot: usize,
    sc_slot: usize,
) -> Result<ObjId, KError> {
    let tcb_cap = m.retype(arena, ObjType::Tcb, 0, 0)?;
    let tcb_obj = m.cap_obj(tcb_cap)?;
    crate::proc_spawn::place(m, root, tcb_slot, tcb_cap)?;
    let sc_cap = m.retype(arena, ObjType::SchedContext, 0, 0)?;
    crate::proc_spawn::place(m, root, sc_slot, sc_cap)?;
    let tcb = SlotRef::new(root, tcb_slot);
    let sc = SlotRef::new(root, sc_slot);
    m.tcb_configure(tcb, Some(cspace))?;
    m.tcb_set_fault_ep(tcb, fault_ep)?;
    let hart = vifast_plat_riscv64::smp::hart_index();
    let online = vifast_plat_riscv64::smp::online_mask();
    let all = if online != 0 { online } else { 1u64 << hart };
    m.tcb_set_affinity(tcb, all)?;
    m.tcb_set_home(tcb, hart as u16)?;
    m.tcb_set_affinity(tcb, 1u64 << hart)?;
    m.sched_control_configure(
        ctl,
        sc,
        crate::proc_spawn::SPAWN_BUDGET_TICKS,
        crate::proc_spawn::SPAWN_PERIOD_NS,
    )?;
    m.set_sched_params(tcb, Some(sc))?;
    m.tcb_set_priority(
        tcb,
        crate::proc_spawn::SPAWN_PRIORITY,
        crate::proc_spawn::SPAWN_MAX_PRIORITY,
    )?;
    m.start_tcb(tcb_obj)?;
    Ok(tcb_obj)
}

/// Trả `SPAWN_REPLY(err, 0)` cho shell rồi trả `Err`.
fn refuse(tcb_k: ObjId, reply: SlotRef, code: u64) -> Outcome {
    crate::proc_spawn::reply_msg(tcb_k, reply, code, 0);
    Err(code)
}

/// **`KT-826`** — vì sao phải "mồi" bảng object: `Machine::alloc_object_slot` chỉ tái chế ô
/// object **chết** khi watermark `n_objects` chạm trần 1.024 (`KT-469`), còn `VSpace.Retype` đòi
/// ô `VSpace` phải có chỉ số `< 255` (`VmObjMeta.owner: u8`, `VS_NONE = 255`). Ảnh General đã
/// dùng ~199 object (watermark ~220) ⇒ chỉ tạo thêm ~3 `VSpace` là chạm trần 255 **vĩnh viễn**
/// (watermark không giảm) dù `Revoke` đã trả `VSpace`. Mồi tới trần 1.024 bằng Frame 4 KiB từ
/// chính `Untyped` của loader rồi `Revoke` hết theo thứ tự ngược: **0 byte arena** (Frame chỉ
/// tiêu cửa sổ PA), mọi object/cap/PA trả sạch, `n_objects = 1.024` ⇒ từ đây mọi `Retype` dùng
/// lại ô chết thấp nhất (`< 255` cho `VSpace`) ⇒ `spawn`/`Revoke` lặp lại **vô hạn** mà `VSpace`
/// vẫn được thu hồi thật (không giữ VSpace mồ côi). Trả số Frame đã mồi (0 ⇒ không mồi được,
/// pool vẫn chạy nhưng `VSpace` chỉ tái dùng tới trần 255 — fail-closed, không PANIC).
fn prime_object_slots(untyped: CapId) -> usize {
    let mut caps = [0u32; 1024];
    core_bridge::with_machine(|m| {
        let mut arch = KernelRootArchVm::new();
        let mut n = 0usize;
        while n < caps.len() {
            match m.retype_vm_cap(&mut arch, untyped, ObjType::Frame, 12) {
                Ok(cap) => {
                    caps[n] = cap;
                    n += 1;
                }
                Err(_) => break,
            }
        }
        let mut i = n;
        while i > 0 {
            i -= 1;
            let _ = m.revoke_cap_with_vm(&mut arch, caps[i]);
        }
        let _ = m.drain_flushes(vifast_plat_riscv64::obj::run_flush);
        n
    })
}

/// Một lượt `spawn` (`profile-general`): chọn ô trống, nạp ảnh, dựng TCB/SC, trả `pid`.
pub fn spawn(
    bytes: usize,
    untyped: CapId,
    root: ObjId,
    fault_ep: SlotRef,
    tcb_k: ObjId,
    reply: SlotRef,
) -> Outcome {
    let us = SlotRef::new(root, 0);
    let cspace = SlotRef::new(root, SLOT_CSPACE);
    let ctl = SlotRef::new(root, ep::CTL);
    let mut pool = POOL_RT.lock();
    if !pool.ready && !init_pool(&mut pool, us, root, untyped) {
        return refuse(tcb_k, reply, crate::proc_spawn::ERR_NO_MEMORY);
    }
    let Some(index) = pool.entries.iter().position(|entry| entry.is_none()) else {
        return refuse(tcb_k, reply, crate::proc_spawn::ERR_BUSY);
    };
    let stream = proc_exec::stream();
    if stream.path_len == 0 || stream.path_len > proc_exec::MAX_PATH {
        return refuse(tcb_k, reply, crate::proc_spawn::ERR_BAD_PATH);
    }
    if bytes == 0 {
        return refuse(tcb_k, reply, crate::proc_spawn::ERR_EMPTY);
    }
    if bytes > proc_exec::MAX_ELF_BYTES {
        return refuse(tcb_k, reply, crate::proc_spawn::ERR_REFUSED);
    }
    if stream.argc + 1 > proc_exec::ARGV_MAX_ARGS {
        return refuse(tcb_k, reply, crate::proc_spawn::ERR_ARGS);
    }
    let va_slot = VA_SLOTS[index];
    let tcb_slot = TCB_SLOTS[index];
    let sc_slot = SC_SLOTS[index];
    let arena_slot = ARENA_SLOTS[index];
    let loaded = match proc_exec::with_elf(bytes, |elf| {
        user::load_init_slot_with_stack(elf, untyped, va_slot, crate::proc_spawn::SPAWN_STACK_PAGES)
    }) {
        Ok(loaded) => loaded,
        Err(error) => return refuse(tcb_k, reply, code_of(error)),
    };
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.flags_ok || !loaded.high_half_unmapped {
        loaded.release();
        return refuse(tcb_k, reply, crate::proc_spawn::ERR_REFUSED);
    }
    let entry_arg = proc_exec::with_args(stream.args_len, |args| {
        proc_exec::write_spawn_argv(&loaded, &stream.path[..stream.path_len], stream.argc, args)
    });
    let Some(entry_arg) = entry_arg else {
        loaded.release();
        return refuse(tcb_k, reply, crate::proc_spawn::ERR_ARGS);
    };
    let arena = SlotRef::new(root, arena_slot);
    let built = core_bridge::with_machine(|m| {
        configure(m, arena, root, cspace, fault_ep, ctl, tcb_slot, sc_slot)
    });
    let tcb_obj = match built {
        Ok(tcb_obj) => tcb_obj,
        Err(error) => {
            loaded.release();
            let _ = core_bridge::with_machine(|m| m.revoke(root, Some(arena_slot)));
            return refuse(tcb_k, reply, code_of_kerror(error));
        }
    };
    let mut tf = TrapFrame::zeroed();
    tf.x[REG_SP] = USER_STACK_TOP;
    tf.x[REG_A0] = entry_arg;
    tf.sepc = loaded.entry;
    let mut path = [0u8; proc_exec::MAX_PATH];
    path[..stream.path_len].copy_from_slice(&stream.path[..stream.path_len]);
    let (entry, vspace, pages, check_ok) = (
        loaded.entry,
        loaded.vspace,
        loaded.pages.len(),
        loaded.check_ok,
    );
    let task = Task::new(va_slot, loaded, tf);
    pool.entries[index] = Some(Entry {
        task,
        tcb: tcb_obj,
        va_slot,
        tcb_slot,
        sc_slot,
        arena_slot,
        notified: false,
    });
    crate::proc_spawn::reply_msg(tcb_k, reply, 0, u64::from(tcb_obj));
    Ok(Spawned {
        pid: tcb_obj,
        bytes,
        entry,
        vspace,
        path,
        path_len: stream.path_len,
        argc: stream.argc + 1,
        pages,
        check_ok,
        va_slot,
        tcb_slot,
        sc_slot,
        pool_slot: index,
    })
}

/// **`KT-826`** — dòng evidence của một lượt `spawn` thành công trên `profile-general`.
pub fn evidence(platform: &Riscv64Virt, made: &Spawned) {
    let shown = core::str::from_utf8(&made.path[..made.path_len]).unwrap_or("?");
    let counts = vifast_plat_riscv64::obj::layer().counts();
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product spawn: path={} pid={} tcb={} va_slot={} tcb_slot={} sc_slot={} pool={} bytes={} entry=0x{:x} vspace={} argv={} pages={} check={} objects={} caps={} mappings={} vspaces={}",
        shown,
        made.pid,
        made.pid,
        made.va_slot,
        made.tcb_slot,
        made.sc_slot,
        made.pool_slot,
        made.bytes,
        made.entry,
        made.vspace,
        made.argc,
        made.pages,
        made.check_ok as u8,
        counts.objects,
        counts.caps,
        counts.mappings,
        counts.vspaces
    );
}

/// Trạng thái TCB của con (`None` ⇔ object đã chết).
fn tcb_state(tcb: ObjId) -> Option<TcbState> {
    core_bridge::with_machine(|m| m.tcb_state(tcb).ok())
}

/// Reap một con: trả `VSpace`/`PageTable`/`Frame` (`LoadedInit::release`) rồi `revoke` arena con
/// (finalise `Tcb`/`SchedContext`, reset byte arena về 0) và in dòng đo. Trả `None` để caller xoá ô.
fn reap(platform: &Riscv64Virt, pool: &mut Pool, index: usize, entry: Entry) {
    let inactive: u8 = matches!(tcb_state(entry.tcb), Some(TcbState::Inactive)) as u8;
    entry.task.loaded.release();
    let _ = core_bridge::with_machine(|m| m.revoke(pool.root, Some(entry.arena_slot)));
    let counts = vifast_plat_riscv64::obj::layer().counts();
    let spawn_caps = spawn_scope_caps(pool.root);
    let core_used = core_bridge::with_machine(|m| m.total_used());
    let check = vifast_plat_riscv64::obj::layer().check_objmem().is_ok();
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product spawn reap: pid={} va_slot={} tcb_slot={} sc_slot={} arena_slot={} inactive={} objects={} caps={} spawn_caps={} mappings={} vspaces={} frames={} page_tables={} core_used={} check={}",
        entry.tcb,
        entry.va_slot,
        entry.tcb_slot,
        entry.sc_slot,
        entry.arena_slot,
        inactive,
        counts.objects,
        counts.caps,
        spawn_caps,
        counts.mappings,
        counts.vspaces,
        counts.frames,
        counts.page_tables,
        core_used,
        check as u8
    );
    pool.entries[index] = None;
}

/// Một lượt chạy U-mode cho **mỗi** con sống trong pool (gọi mỗi vòng chính). `after_turn` là
/// `service` của kernel (forward `FaultKind::Exit` sang `procsrv` ngay sau lượt con).
pub fn serve<F: FnMut()>(platform: &Riscv64Virt, mut after_turn: F) {
    let mut guard = POOL_RT.lock();
    if !guard.ready {
        return;
    }
    let mut index = 0usize;
    while index < POOL {
        let Some(entry) = guard.entries[index] else {
            index += 1;
            continue;
        };
        if entry.notified {
            if matches!(tcb_state(entry.tcb), Some(TcbState::Inactive)) {
                reap(platform, &mut guard, index, entry);
            }
            index += 1;
            continue;
        }
        let mut task = entry.task;
        let stop = crate::proc_rt::turn(&mut task, entry.tcb);
        after_turn();
        match stop {
            Some(Stop::Exit { .. }) => {
                crate::proc_spawn::exit_line(platform, entry.tcb, stop);
                guard.entries[index] = Some(Entry {
                    task,
                    notified: true,
                    ..entry
                });
                if matches!(tcb_state(entry.tcb), Some(TcbState::Inactive)) {
                    let e = Entry {
                        task,
                        notified: true,
                        ..entry
                    };
                    reap(platform, &mut guard, index, e);
                }
            }
            Some(Stop::Halt { .. }) | Some(Stop::Fault) => {
                let code = match stop {
                    Some(Stop::Halt { code }) => code,
                    _ => FAULT_EXIT_CODE,
                };
                core_bridge::with_machine(|m| {
                    if m.tcb_info_obj(entry.tcb)
                        .map(|i| i.exit_code.is_none())
                        .unwrap_or(false)
                    {
                        let _ = m.exit(entry.tcb, code);
                    }
                });
                crate::proc_spawn::exit_line(platform, entry.tcb, stop);
                after_turn();
                guard.entries[index] = Some(Entry {
                    task,
                    notified: true,
                    ..entry
                });
                if matches!(tcb_state(entry.tcb), Some(TcbState::Inactive)) {
                    let e = Entry {
                        task,
                        notified: true,
                        ..entry
                    };
                    reap(platform, &mut guard, index, e);
                }
            }
            Some(Stop::Yield) | Some(Stop::Blocked(_)) | Some(Stop::Preempt) => {
                guard.entries[index] = Some(Entry { task, ..entry });
            }
            None => {
                // TCB không `Ready`: hoặc đang `BlockedOn*` (bình thường) hoặc đã bị
                // `service()` kết liễu (`EV_KILL` → `Machine::exit`) ⇒ `Inactive` ⇒ in exit + reap.
                if matches!(tcb_state(entry.tcb), Some(TcbState::Inactive)) {
                    let code = core_bridge::with_machine(|m| {
                        m.tcb_info_obj(entry.tcb).ok().and_then(|i| i.exit_code)
                    })
                    .unwrap_or(KILL_EXIT_CODE);
                    crate::proc_spawn::exit_line(platform, entry.tcb, Some(Stop::Exit { code }));
                    let e = Entry { task, ..entry };
                    reap(platform, &mut guard, index, e);
                } else {
                    guard.entries[index] = Some(Entry { task, ..entry });
                }
            }
        }
        index += 1;
    }
}

/// Danh sách `pid` (TCB `ObjId`) của các con còn trong pool — `proc_rt` đồng bộ vào `Svc` để
/// `ps` liệt kê và `EV_KILL` chỉ kết liễu **con của mình**.
pub fn live() -> [u32; POOL] {
    let guard = POOL_RT.lock();
    let mut out = [0u32; POOL];
    let mut index = 0usize;
    while index < POOL {
        if let Some(entry) = guard.entries[index] {
            out[index] = entry.tcb;
        }
        index += 1;
    }
    out
}

/// **`KT-826`** (`DM-13`) — chính sách `kill <pid>` của `profile-general`: chỉ con trong pool
/// (`spawn_pids`) được `Machine::exit(tcb, 137)` (fault `Exit` về `procsrv` ⇒ `wait` code 137);
/// pid dịch vụ lõi/khác ⇒ `3` (Refused), pid không có TCB sống ⇒ `2` (NotFound). In dòng
/// `# product spawn kill:` và trả `KILL_RESULT(pid, code)` cho `procsrv`. Trả `code == 0`.
pub fn kill(
    m: &mut vifast_plat_riscv64::KernelMachine,
    spawn_pids: &[u32; POOL],
    pid: ObjId,
    tcb_k: ObjId,
    fault_ep: SlotRef,
) -> bool {
    let mut code: u64 = 2;
    let mut child: u8 = 0;
    if spawn_pids.contains(&pid) {
        child = 1;
        match m.tcb_info_obj(pid) {
            Ok(info) if info.exit_code.is_some() => {}
            Ok(info) if info.state.is_live() => match m.exit(pid, KILL_EXIT_CODE) {
                Ok(()) => code = 0,
                Err(_) => code = 3,
            },
            _ => {}
        }
    } else if matches!(
        m.tcb_state(pid),
        Ok(state) if !matches!(state, TcbState::Inactive | TcbState::Dead)
    ) {
        // TCB sống không thuộc pool ⇒ dịch vụ lõi/khác (procsrv/shell/fs/…).
        code = 3;
    }
    {
        let mut w = PlatformWriter(&Riscv64Virt);
        let _ = writeln!(
            w,
            "# product spawn kill: pid={} code={} child={}",
            pid, code, child
        );
    }
    let _ = m.nb_send(
        tcb_k,
        fault_ep,
        msg(KILL_RESULT, &[u64::from(pid), code, 0, 0]),
    );
    code == 0
}

/// **`KT-826`** (`DM-13`) — `PS_REPLY` của `profile-general`: 3 dịch vụ nền (`base`) + các con
/// `spawn` đang sống (`spawn_pids`), tối đa 8 ô, đóng gói `(id << 5) | state<<1 | suspended`
/// vào **4 word** (shell đọc đủ 4 word = 8 ô). Trả `(words, số ô thật)`.
pub fn ps_words(
    m: &mut vifast_plat_riscv64::KernelMachine,
    base: [ObjId; 3],
    spawn_pids: &[u32; POOL],
) -> ([u64; 4], usize) {
    let mut ids = [0u32; 8];
    let mut want = 0usize;
    for id in base {
        ids[want] = id;
        want += 1;
    }
    for id in spawn_pids {
        if *id != 0 {
            ids[want] = *id;
            want += 1;
        }
    }
    let mut entries = [0u64; 8];
    let mut n = 0usize;
    for id in &ids[..want] {
        let Ok(state) = m.tcb_state(*id) else {
            continue;
        };
        let suspended = m
            .tcb_info_obj(*id)
            .map(|info| info.suspended)
            .unwrap_or(false);
        entries[n] = (u64::from(*id) << 5) | ((state.index() as u64) << 1) | u64::from(suspended);
        n += 1;
    }
    let mut words = [0u64; 4];
    for (i, entry) in entries.iter().take(n).enumerate() {
        words[i / 2] |= (entry & 0xFFFF) << ((i % 2) * 16);
    }
    (words, n)
}
