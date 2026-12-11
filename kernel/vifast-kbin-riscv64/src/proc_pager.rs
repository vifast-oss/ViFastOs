// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-472`** (`D2-321` Tường #3) — pager **của kernel** cho ảnh sản phẩm `product-pager`:
//! fault U-mode đi **đúng** đường ABI (`on_u_exception` → `Machine::inject_fault` → `fault_ep`)
//! thay vì `PANIC` cả máy (chính sách cũ `trap.rs:190-221` của `549f3ca`).
//!
//! # Hai chính sách của pager (đúng tiêu chí nghiệm thu)
//!
//! 1. **Demand page fault** — VA nằm trong cửa sổ demand ([`DEMAND_VA`], PTE chưa có): pager
//!    `Untyped.Retype(Frame, 12)` + ghi mẫu [`DEMAND_MAGIC`] vào PA của Frame + `Frame.Map`
//!    (`R|W|U|NX`) vào **đúng** VSpace của tác vụ lỗi, **rồi** `Reply` cho nó. Tác vụ rời
//!    `BlockedOnReply` ⇒ `Ready` với trapframe còn `sepc` = instruction lỗi ⇒ **chạy lại đúng**
//!    instruction và đọc được mẫu (`demand_fault_resumed=1`).
//! 2. **Crash isolation** — VA ngoài cửa sổ (vd `NULL`): pager **kết liễu đúng** TCB đó
//!    (`transition_tcb → Inactive`, hủy luôn `Reply.caller` qua hook trạng thái). Kernel + các
//!    tác vụ khác sống tiếp (`fault_killed=1`, 0 `PANIC`, tác vụ "live" sau đó `Exit(0)`).
//!
//! # Vì sao pager ở **kernel** (S-mode) chứ không phải server U-mode
//!
//! `D2-321` chốt phạm vi task: dựng pager trong `kbin-riscv64/src/proc_pager.rs`. Pager chạy
//! cùng lượt scheduler của runtime nên **không** cần thêm `Untyped`/khe `MAX_PROCS` cho một
//! server U-mode (ảnh `product-all` đã dùng 6/6 khe) và **không** đổi ABI: fault vẫn được giao
//! qua `fault_ep` y như một `Call` thường, đúng hợp đồng core `KT-26`.
//!
//! # Kênh fault (một chiều, không đoán)
//!
//! `inject_fault` (core) đẩy fault vào `fault_ep` là **Call**; pager `recv` với cap `Reply` nên
//! tác vụ lỗi rơi vào `BlockedOnReply` và `Reply` chính là thứ đánh thức nó. Danh tính +
//! `FaultKind` pager đọc từ `take_last_fault` của **core** (không tự suy từ trapframe của
//! runtime) — cùng khuôn `proc_demo::service` đang dùng cho fault `Exit`.

use core::fmt::Write;

use vifast_core::vm::{MapFlags, ObjKind};
use vifast_core::{CapId, NonReadyTarget, ObjId, ObjType, SlotRef, TcbState};
use vifast_plat_common::fault::FAULT_STATS;
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::trap::{TrapFrame, REG_SP};
use vifast_plat_riscv64::user::{self, LoadedInit, Stop};
use vifast_plat_riscv64::{core_bridge, obj, pager_fault, user_run, Riscv64Virt};

/// BỐN chương trình U-mode của ảnh — mỗi chương trình một ELF riêng (`build.rs`), một VSpace.
/// `KT-711b` thêm `pager_share.elf`: **client B** demand-fault **cùng** VA/Frame PA với A.
static DEMAND_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pager_demand.elf"));
static SHARE_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pager_share.elf"));
static KILL_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pager_kill.elf"));
static LIVE_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pager_live.elf"));

/// Một nguồn dữ liệu/VA/marker của trang backend — dùng chung với hai client (`#[path]`), nên
/// kernel và app không thể lệch số (KT-711b).
#[path = "../init/pager_page_common.rs"]
mod page;

/// VA **chưa** map mà hai client chạm — một nguồn số với `init/pager_page_common.rs`.
pub const DEMAND_VA: u64 = page::DEMAND_VA;
/// Word đầu pager ghi vào trang demand trước `Frame.Map`; app kiểm lại (một nguồn).
pub const DEMAND_MAGIC: u64 = page::MAGIC;

/// Trang backend (512 word) — nguồn **duy nhất** của nội dung trang demand. Kernel chép nguyên
/// trang từ đây **một lần** ở lượt miss; lượt hit không đọc lại (đếm `backend_reads`).
static BACKEND_PAGE: [u64; page::PAGE_WORDS] = page::backend_page();

// ---------------------------------------------------------------- bố cục cspace của ảnh
/// Cap `Untyped` nhận từ boot (`obj.untyped0`) — nguồn của TCB/SC/Endpoint/Reply/Frame.
const SLOT_UNTYPED: usize = 0;
/// `Endpoint` **fault** — đích của `Machine::inject_fault` (một chiều, đúng ABI).
const SLOT_FAULT: usize = 1;
/// Cap `Reply` pager dùng để đánh thức tác vụ demand (không dùng cho ca kill).
const SLOT_REPLY: usize = 2;
/// Cap `SchedControl`.
const SLOT_CTL: usize = 3;
/// Cap `CNode` của chính cspace (mọi TCB `Tcb.Configure(cspace)` trỏ vào đây).
const SLOT_CSPACE: usize = 20;
/// Ô cap TCB — `T_PAGER` + bốn tác vụ (A, B, kill, live).
const TCB_SLOTS: [usize; 5] = [10, 11, 12, 13, 14];
/// Ô cap `SchedContext` tương ứng.
const SC_SLOTS: [usize; 5] = [30, 31, 32, 33, 34];
/// Số TCB kernel dựng.
const N_TCB: usize = 5;
/// TCB **nhận** `fault_ep` (pager) — không bao giờ chạy U-mode.
const T_PAGER: usize = 0;
/// Tác vụ ca (a) — demand page fault (lượt **miss**).
const T_DEMAND: usize = 1;
/// Tác vụ ca (a2, `KT-711b`) — demand-fault **cùng VA/Frame PA** (lượt **hit**).
const T_SHARE: usize = 2;
/// Tác vụ ca (b) — đọc `NULL` rồi bị kết liễu.
const T_KILL: usize = 3;
/// Tác vụ **sống sót** sau ca kill (chứng minh OS sống nguyên).
const T_LIVE: usize = 4;
/// Ô dải VA user (`MAX_PROCS = 6`) — tách bốn tác vụ như `proc_rt` làm với procsrv/shell.
const SLOT_DEMAND: usize = 2;
/// Ô dải VA của client B — khác ô **và** khác VSpace với A (cùng VA ảo, khác PA ban đầu).
const SLOT_SHARE: usize = 5;
const SLOT_KILL: usize = 3;
const SLOT_LIVE: usize = 4;
/// Trần lượt chạy mỗi tác vụ — boot hỏng phải **dừng** (fail-closed), không treo im lặng.
const MAX_TURNS: usize = 32;

/// Tác vụ U-mode do runtime này chạy (cùng hình `proc_rt::Task`, chỉ giữ phần pager cần).
struct Task {
    /// Ô dải VA user ([`user::set_active_slot`]).
    slot: usize,
    loaded: LoadedInit,
    tf: TrapFrame,
    exited: bool,
}

impl Task {
    /// Tác vụ mới: `sp` user + entry từ ảnh đã nạp (`proc_rt::Task::new` + `prime`).
    fn new(slot: usize, loaded: LoadedInit) -> Self {
        let mut tf = TrapFrame::zeroed();
        tf.x[REG_SP] = user::USER_STACK_TOP;
        tf.sepc = loaded.entry;
        Self {
            slot,
            loaded,
            tf,
            exited: false,
        }
    }

    /// Trả VSpace/Frame của ảnh về `Untyped` (không rò sau khi tác vụ chết).
    fn release(&mut self) {
        self.loaded.release();
    }
}

/// Cap/slot kernel dựng cho bốn TCB (một chỗ duy nhất — pager không đoán số ô).
struct Rig {
    /// Cap `Untyped` nguồn (dùng cho `Frame` demand).
    untyped: CapId,
    fault: SlotRef,
    /// `ObjId` của `Endpoint` fault — đọc **hàng gửi** ở đầu nhận (`KT-713`).
    fault_obj: ObjId,
    reply: SlotRef,
    tcb_obj: [ObjId; N_TCB],
}

/// Kết quả **một** lượt phục vụ fault — evidence + điều khiển vòng chạy.
enum Action {
    /// Đã `Frame.Map` + `Reply`: tác vụ chạy lại **đúng** instruction lỗi.
    Resumed {
        /// PA của Frame vừa map (số đo, không phải hằng).
        pa: u64,
        /// VA đã được phục vụ (một nguồn: `DEMAND_VA` của cả kernel và app).
        va: u64,
        /// `true` ⇔ lượt này **hit** page cache (không đọc backend, không cấp Frame mới).
        hit: bool,
    },
    /// Đã kết liễu đúng tác vụ lỗi (cách ly) — kernel sống.
    Killed,
    /// Lỗi nội bộ của pager ⇒ fail-closed **có tên** (runner đỏ vì thiếu `ok=1`).
    Failed(&'static str),
}

/// Số đo của một boot — in ra ở dòng tổng kết (không viết tay trong tài liệu).
#[derive(Default)]
struct Stats {
    /// Số fault U-mode đã đi qua `inject_fault` thành công.
    faults: u32,
    /// Số lần demand map + reply.
    mapped: u32,
    /// Số tác vụ bị kết liễu.
    killed: u32,
    /// Số lần đọc **backend** (chỉ lượt miss) — `KT-711b`: hai client chia sẻ ⇒ đúng một.
    backend_reads: u32,
    /// Số lượt **hit** page cache (không đọc backend, map lại đúng Frame).
    hits: u32,
    /// Số Frame **cấp mới** cho trang demand (hai client ⇒ đúng một).
    frames: u32,
    /// PA của lượt phục vụ gần nhất (để so `same_pa` giữa hai client).
    last_pa: Option<u64>,
    /// Lượt phục vụ gần nhất có hit page cache không.
    last_hit: bool,
}

/// Page cache **một trang** của pager — `KT-711b`: khoá theo VA, giữ Cap Frame + PA.
///
/// Chỉ một entry là đủ cho tiêu chí C6 (hai client cùng một VA); entry giữ **Cap Frame** để lượt
/// hit map lại đúng Frame đó vào VSpace khác, không `Retype` Frame thứ hai.
struct PageCache {
    /// Cap `Frame` của trang đã nạp (None = cache rỗng).
    frame: Option<CapId>,
    /// VA đã nạp.
    va: u64,
    /// PA thật của Frame (một nguồn: `frame_pa` của object layer).
    pa: u64,
}

// ------------------------------------------------ sổ "pager giao đúng một lần" (`KT-713`)

/// Trần sổ `(client, va)` của ảnh — ba cặp (A, B, kill) + dư; tràn là **fail-closed** (`ok=0`).
const LEDGER_SLOTS: usize = 8;

/// Một dòng sổ `(client, va)`: số lần **giao** Call và số lần **xử lý** đã quan sát.
#[derive(Clone, Copy)]
struct OnceEntry {
    /// `ObjId` TCB của client (danh tính **của core**, không phải nhãn ở runtime).
    client: ObjId,
    /// VA mang trong `pager.fault`.
    va: u64,
    /// Số lần Call đã ra khỏi `fault_ep` cho cặp này (đo ở **đầu nhận**).
    delivered: u32,
    /// Số lần pager áp chính sách cho cặp này (map+reply, hoặc kết liễu).
    processed: u32,
}

/// Sổ rỗng dùng cho khởi tạo mảng cố định.
const EMPTY_ENTRY: OnceEntry = OnceEntry {
    client: 0,
    va: 0,
    delivered: 0,
    processed: 0,
};

/// Bằng chứng "pager giao **đúng một lần**" của **một** boot (`KT-713`, N3/T31).
///
/// # Vì sao đếm ở **đầu nhận**
///
/// Sổ cũ `ktest_vfs_once.rs` (bị xoá ở `KT-422c`) tự đối chiếu sổ của chính harness (nợ
/// `D2-136`). Sổ này chỉ ghi nhận thứ **quan sát được ở phía nhận**:
///
/// 1. `delivery` — Call đã được **lấy ra khỏi `fault_ep`** (`recv`) và mang danh tính
///    `(client, va)` của **core** (`take_last_fault`); sau mỗi lượt hàng gửi phải **rỗng**.
/// 2. `processing` — pager đã **áp chính sách** cho Call đó (`Frame.Map`+`Reply`, hoặc kết liễu).
///
/// Bất biến của ảnh: mỗi `pager.fault(client, va)` có `delivered` đúng một, `processed` đúng
/// một, `duplicates` bằng không, và `faults == delivered == processed`.
///
/// **Phạm vi**: chỉ fault `FaultKind::Vm` (`pager.fault`). Fault `Exit(14)` cũng đi `fault_ep`
/// nhưng pager chỉ `drain` (không có VA, không áp chính sách) nên **không** vào sổ — nếu tính
/// chung sẽ đụng khoá `(client, 0)` của ca đọc `NULL`.
struct OnceLedger {
    entries: [OnceEntry; LEDGER_SLOTS],
    used: usize,
    /// Số fault U-mode thật đã phục vụ (một `Stop::Fault` một lần).
    faults: u32,
    /// Tổng số Call `Vm` đã lấy ra khỏi `fault_ep`.
    delivered: u32,
    /// Tổng số lần áp chính sách.
    processed: u32,
    /// Số lần **vượt mức một** (giao lặp hoặc xử lý lặp).
    duplicates: u32,
    /// Tràn sổ — fail-closed, không bao giờ được xảy ra với ảnh này.
    overflow: bool,
}

impl OnceLedger {
    /// Sổ rỗng của một boot.
    fn new() -> Self {
        Self {
            entries: [EMPTY_ENTRY; LEDGER_SLOTS],
            used: 0,
            faults: 0,
            delivered: 0,
            processed: 0,
            duplicates: 0,
            overflow: false,
        }
    }

    /// Ô của cặp `(client, va)`; chưa có thì thêm (tràn ⇒ `overflow`, trả `None`).
    fn slot(&mut self, client: ObjId, va: u64) -> Option<&mut OnceEntry> {
        let mut i = 0usize;
        while i < self.used {
            if self.entries[i].client == client && self.entries[i].va == va {
                return self.entries.get_mut(i);
            }
            i += 1;
        }
        if self.used >= LEDGER_SLOTS {
            self.overflow = true;
            return None;
        }
        self.entries[self.used] = OnceEntry {
            client,
            va,
            delivered: 0,
            processed: 0,
        };
        self.used += 1;
        self.entries.get_mut(self.used - 1)
    }

    /// Ghi **một** lần **giao** Call cho `(client, va)` — gọi ngay sau `recv` thành công.
    fn delivery(&mut self, client: ObjId, va: u64) {
        self.delivered += 1;
        let duplicate = match self.slot(client, va) {
            Some(entry) => {
                entry.delivered += 1;
                entry.delivered > 1
            }
            None => true,
        };
        if duplicate {
            self.duplicates += 1;
        }
    }

    /// Ghi **một** lần **xử lý** (áp chính sách) cho `(client, va)`.
    fn processing(&mut self, client: ObjId, va: u64) {
        self.processed += 1;
        let duplicate = match self.slot(client, va) {
            Some(entry) => {
                entry.processed += 1;
                entry.processed > 1
            }
            None => true,
        };
        if duplicate {
            self.duplicates += 1;
        }
    }

    /// Số **client phân biệt** (TCB) đã có fault — một client một cặp ở ảnh này.
    fn clients(&self) -> u32 {
        let mut count = 0u32;
        let mut i = 0usize;
        while i < self.used {
            let mut j = 0usize;
            let mut seen = false;
            while j < i {
                if self.entries[j].client == self.entries[i].client {
                    seen = true;
                    break;
                }
                j += 1;
            }
            if !seen {
                count += 1;
            }
            i += 1;
        }
        count
    }

    /// `true` ⇔ **mọi** bất biến đúng: mỗi cặp giao một, xử lý một; không trùng; không tràn.
    fn ok(&self) -> bool {
        if self.overflow || self.used == 0 || self.duplicates != 0 {
            return false;
        }
        if self.faults != self.delivered || self.faults != self.processed {
            return false;
        }
        let mut i = 0usize;
        while i < self.used {
            if self.entries[i].delivered != 1 || self.entries[i].processed != 1 {
                return false;
            }
            i += 1;
        }
        true
    }
}

/// Dừng boot **có tên** khi pager không giữ được bất biến của nó (fail-closed, không im lặng).
fn fail(platform: &Riscv64Virt, why: &str) -> ! {
    let mut w = PlatformWriter(platform);
    let _ = writeln!(w, "# pager fail: {why}");
    platform.halt(2)
}

/// Dựng cspace: `Untyped` + `Endpoint` fault + `Reply` + `CNode`/`SchedControl` + 4 TCB/SC.
fn build_rig(platform: &Riscv64Virt, untyped: ObjId) -> Rig {
    core_bridge::with_machine(|m| {
        let root = m.add_cnode(64);
        let us = SlotRef::new(root, SLOT_UNTYPED);
        let uc = m.root_cap(untyped);
        m.put_cap(root, SLOT_UNTYPED, uc)
            .expect("KT-472: cap untyped");
        let ep = m
            .retype(us, ObjType::Endpoint, 0, 0)
            .expect("KT-472: retype fault endpoint");
        let fault_obj = m.cap_obj(ep).expect("KT-713: fault endpoint obj");
        m.put_cap(root, SLOT_FAULT, ep)
            .expect("KT-472: put fault endpoint");
        let rep = m
            .retype(us, ObjType::Reply, 0, 0)
            .expect("KT-472: retype reply");
        m.put_cap(root, SLOT_REPLY, rep).expect("KT-472: put reply");
        let cs = m.root_cap(root);
        m.put_cap(root, SLOT_CSPACE, cs)
            .expect("KT-472: cap cspace");
        let ctl = m
            .retype(us, ObjType::SchedControl, 0, 0)
            .expect("KT-472: retype SchedControl");
        m.put_cap(root, SLOT_CTL, ctl).expect("KT-472: cap ctl");
        let ctl = SlotRef::new(root, SLOT_CTL);
        let cspace = SlotRef::new(root, SLOT_CSPACE);
        let mut tcb = [SlotRef::new(root, 0); N_TCB];
        let mut tcb_obj = [0u32; N_TCB];
        let mut sc = [SlotRef::new(root, 0); N_TCB];
        for i in 0..N_TCB {
            let tcap = m
                .retype(us, ObjType::Tcb, 0, 0)
                .expect("KT-472: retype TCB");
            m.put_cap(root, TCB_SLOTS[i], tcap)
                .expect("KT-472: put TCB");
            let scap = m
                .retype(us, ObjType::SchedContext, 0, 0)
                .expect("KT-472: retype SC");
            m.put_cap(root, SC_SLOTS[i], scap).expect("KT-472: put SC");
            tcb[i] = SlotRef::new(root, TCB_SLOTS[i]);
            tcb_obj[i] = m.cap_obj(tcap).expect("KT-472: tcb obj");
            sc[i] = SlotRef::new(root, SC_SLOTS[i]);
        }
        let fault = SlotRef::new(root, SLOT_FAULT);
        for i in 0..N_TCB {
            m.tcb_configure(tcb[i], Some(cspace))
                .expect("KT-472: tcb cspace");
            // TCB pager **nhận** fault nên không cần `fault_ep`; ba tác vụ U-mode thì cần.
            if i != T_PAGER {
                m.tcb_set_fault_ep(tcb[i], fault).expect("KT-472: fault_ep");
            }
            m.sched_control_configure(ctl, sc[i], 1_000, 10_000)
                .expect("KT-472: SC");
            m.set_sched_params(tcb[i], Some(sc[i]))
                .expect("KT-472: sched params");
            m.tcb_set_priority(tcb[i], 5, 10).expect("KT-472: priority");
            m.start_tcb(tcb_obj[i]).expect("KT-472: Ready");
        }
        {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# pager: rig root={} tcb={} pager={} fault_ep_slot={} reply_slot={} cspace_slot={}",
                root, N_TCB, tcb_obj[T_PAGER], SLOT_FAULT, SLOT_REPLY, SLOT_CSPACE
            );
        }
        Rig {
            untyped: uc,
            fault,
            fault_obj,
            reply: SlotRef::new(root, SLOT_REPLY),
            tcb_obj,
        }
    })
}

/// Nạp **một** chương trình U-mode vào ô dải VA `slot`; lỗi ⇒ fail-closed (không chạy nửa đường).
fn load_app(
    platform: &Riscv64Virt,
    untyped: CapId,
    elf: &'static [u8],
    slot: usize,
    name: &str,
) -> Task {
    let loaded = match user::load_init_slot(elf, untyped, slot) {
        Ok(loaded) => loaded,
        Err(error) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# pager load: name={name} that bai kind={} ({:?})",
                error.name(),
                error
            );
            fail(platform, "nap anh U-mode that bai")
        }
    };
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
        fail(platform, "ke hoach nap sai (W^X/co)");
    }
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager load: name={} slot={} vspace=[0x40000000,0x{:x}) asid={} segs={} text={} ro={} data={} stack={} wx={} ok=1",
            name,
            slot,
            loaded.image_end,
            loaded.asid,
            loaded.segments,
            loaded.text_pages,
            loaded.ro_pages,
            loaded.data_pages,
            loaded.stack_pages,
            loaded.wx_pages,
        );
    }
    Task::new(slot, loaded)
}

/// Hạ **một** tác vụ xuống U-mode đúng một lượt (cùng hợp đồng `proc_rt::turn`, bỏ phần IPC).
///
/// `Stop::Fault` **không** đánh dấu `exited`: pager quyết định (map+reply hoặc kết liễu) rồi
/// vòng chạy mới xét lại trạng thái TCB.
fn turn(task: &mut Task, tcb: ObjId) -> Option<Stop> {
    let ready = core_bridge::with_machine(|m| m.tcb_state(tcb).ok() == Some(TcbState::Ready));
    if !ready {
        return None;
    }
    user::set_active_slot(task.slot);
    user::bind_core_tcb(tcb);
    let entered = core_bridge::with_machine(|m| {
        m.transition_tcb(tcb, NonReadyTarget::Running { hart: 0 })
            .is_ok()
    });
    if !entered {
        return None;
    }
    let stop = user::run_task(&task.loaded, &mut task.tf);
    task.tf = user::saved_tf();
    match stop {
        Stop::Exit { .. } | Stop::Halt { .. } => task.exited = true,
        Stop::Yield => {
            core_bridge::with_machine(|m| {
                let _ = m.tcb_yield(tcb);
            });
        }
        Stop::Blocked(_) | Stop::Fault => {}
        // KT-471 — pager không bật timer U-mode nên nhánh này không xảy ra.
        Stop::Preempt => {}
    }
    Some(stop)
}

/// Lấy fault **của một tác vụ** ra khỏi `fault_ep` sau khi pager đã `Reply`/kết liễu (fault
/// `Exit` của lượt trước — phải rút sạch, nếu không lượt sau sẽ nhận nhầm message cũ).
fn drain_fault(rig: &Rig) -> Option<(ObjId, vifast_core::FaultKind)> {
    let _ = core_bridge::with_machine(|m| m.nb_recv(rig.tcb_obj[T_PAGER], rig.fault).ok());
    core_bridge::with_machine(|m| m.take_last_fault(rig.tcb_obj[T_PAGER]).ok().flatten())
}

/// **Đầu nhận** (`KT-713`): lấy fault vừa giao cho pager, ghi sổ **một** lần giao cho
/// `(client, va)`.
///
/// Chỉ fault `Vm` (`pager.fault`) vào sổ; fault `Exit(14)` là đường thoát (pager chỉ `drain`),
/// không có VA và không áp chính sách.
fn take_delivered_fault(
    rig: &Rig,
    ledger: &mut OnceLedger,
) -> Option<(ObjId, vifast_core::FaultKind)> {
    let (pid, kind) =
        core_bridge::with_machine(|m| m.take_last_fault(rig.tcb_obj[T_PAGER]).ok().flatten())?;
    if let vifast_core::FaultKind::Vm { va, .. } = kind {
        ledger.delivery(pid, va);
    }
    Some((pid, kind))
}

/// Phục vụ **một** fault U-mode: `inject_fault` → `fault_ep` → pager `recv` + `Reply`.
fn service_fault(
    rig: &Rig,
    tcb: ObjId,
    vspace: CapId,
    stats: &mut Stats,
    ledger: &mut OnceLedger,
    cache: &mut PageCache,
) -> Action {
    let Some(kind) = FAULT_STATS.last() else {
        return Action::Failed("trap khong phan loai duoc FaultKind");
    };
    // Danh tính VSpace **của core** (fault kind của core mang `ObjId`, không phải nhãn ASID).
    let vspace_obj = core_bridge::with_machine(|m| m.cap_obj(vspace).ok()).unwrap_or(0);
    if vspace_obj == 0 {
        return Action::Failed("khong doi duoc VSpace cap thanh ObjId");
    }
    let core_kind = pager_fault::to_core(kind, vspace_obj);
    // **Đúng** đường ABI của task: `Machine::inject_fault` → `fault_ep` (không PANIC, không tự
    // dựng message — nếu inject lỗi thì đó là bất biến core bị phá, fail-closed).
    if !core_bridge::with_machine(|m| m.inject_fault(tcb, core_kind).is_ok()) {
        return Action::Failed("inject_fault that bai (fault_ep/trang thai TCB)");
    }
    stats.faults += 1;
    ledger.faults += 1;
    // Pager là người nhận `fault_ep`: `Recv` kèm cap `Reply` ⇒ tác vụ lỗi `BlockedOnReply`.
    if !core_bridge::with_machine(|m| {
        m.recv(rig.tcb_obj[T_PAGER], rig.fault, Some(rig.reply))
            .is_ok()
    }) {
        return Action::Failed("pager recv fault that bai");
    }
    let Some((pid, delivered)) = take_delivered_fault(rig, ledger) else {
        return Action::Failed("khong co last_fault sau inject");
    };
    if pid != tcb {
        return Action::Failed("fault cua TCB khac (danh tinh sai)");
    }
    // **Bất biến đầu nhận**: sau `recv`, hàng gửi `fault_ep` phải **rỗng** — Call còn lại là
    // giao lặp (fail-closed, không đoán cặp `(client, va)` của message thừa).
    if core_bridge::with_machine(|m| m.endpoint_send_len(rig.fault_obj).unwrap_or(0)) != 0 {
        return Action::Failed("fault_ep con Call sau recv (giao lap)");
    }
    // VA của `pager.fault` — nguồn là `FaultKind` **của core**, không phải trapframe runtime.
    let fault_va = match delivered {
        vifast_core::FaultKind::Vm { va, .. } => va,
        _ => 0,
    };
    // Chính sách **theo số đo của core**, không theo trapframe của runtime.
    let demand = matches!(
        delivered,
        vifast_core::FaultKind::Vm {
            va,
            access: vifast_core::FaultAccess::Read,
            reason: vifast_core::VmFaultReason::NotMapped,
            ..
        } if va == DEMAND_VA
    );
    if demand {
        // **`KT-711b`** — page cache: lượt đầu **miss** (Retype Frame + đọc backend **một lần**);
        // lượt sau **hit** (map lại **đúng** Cap Frame/PA, không đọc backend, không cấp Frame).
        let layer = obj::layer();
        let hit = cache.frame.is_some() && cache.va == DEMAND_VA;
        let (frame, pa) = if hit {
            match cache.frame {
                Some(frame) => (frame, cache.pa),
                None => return Action::Failed("cache hit nhung khong co Frame"),
            }
        } else {
            let frame = match layer.retype(rig.untyped, ObjKind::Frame, 12) {
                Ok(frame) => frame,
                Err(_) => return Action::Failed("retype Frame loi"),
            };
            let pa = match layer.frame_pa(frame) {
                Ok(pa) => pa,
                Err(_) => return Action::Failed("frame_pa loi"),
            };
            // **Đọc backend đúng một lần cho mỗi VA**: chép nguyên trang 4 KiB từ nguồn tĩnh.
            let mut bytes = [0u8; page::PAGE_BYTES];
            let mut index = 0usize;
            while index < page::PAGE_WORDS {
                bytes[index * 8..index * 8 + 8].copy_from_slice(&BACKEND_PAGE[index].to_le_bytes());
                index += 1;
            }
            if !user::write_frame_page(pa, &bytes) {
                return Action::Failed("ghi trang demand loi (physmap)");
            }
            cache.frame = Some(frame);
            cache.va = DEMAND_VA;
            cache.pa = pa;
            stats.backend_reads += 1;
            stats.frames += 1;
            (frame, pa)
        };
        if layer
            .map(vspace, DEMAND_VA, frame, MapFlags::RW_NX_USER)
            .is_err()
        {
            return Action::Failed("Frame.Map loi");
        }
        let _ = layer.drain_flushes(obj::run_flush);
        // `Reply` — nửa còn lại của hợp đồng resume: tác vụ `Ready` với `sepc` = instruction lỗi.
        if !core_bridge::with_machine(|m| m.reply(rig.tcb_obj[T_PAGER], rig.reply).is_ok()) {
            return Action::Failed("reply loi");
        }
        stats.mapped += 1;
        ledger.processing(pid, fault_va);
        if hit {
            stats.hits += 1;
        }
        stats.last_pa = Some(pa);
        stats.last_hit = hit;
        Action::Resumed {
            pa,
            va: DEMAND_VA,
            hit,
        }
    } else {
        // Cách ly: kết liễu **đúng** TCB lỗi (`BlockedOnReply → Inactive`), hook trạng thái gỡ
        // luôn `Reply.caller` nên không ai chờ reply một tác vụ đã chết.
        if !core_bridge::with_machine(|m| m.transition_tcb(tcb, NonReadyTarget::Inactive).is_ok()) {
            return Action::Failed("ket lieu TCB loi");
        }
        stats.killed += 1;
        ledger.processing(pid, fault_va);
        Action::Killed
    }
}

/// Chạy một tác vụ tới `Exit`/`Halt` (hoặc bị pager kết liễu); fault nào cũng qua pager.
// Tám tham số là **cố ý**: `stats` (số đo), `ledger` (`KT-713`) và `cache` (page cache
// `KT-711b`) là ba sổ độc lập, gộp chúng vào một struct sẽ làm mờ nguồn sở hữu — cùng tiền lệ
// `proc_rt`/`proc_demo` trong crate này.
#[allow(clippy::too_many_arguments)]
fn run_until_end(
    platform: &Riscv64Virt,
    rig: &Rig,
    task: &mut Task,
    tcb: ObjId,
    stats: &mut Stats,
    ledger: &mut OnceLedger,
    cache: &mut PageCache,
    name: &str,
) -> Result<Option<Stop>, &'static str> {
    let mut turns = 0usize;
    while turns < MAX_TURNS && !task.exited {
        turns += 1;
        let Some(stop) = turn(task, tcb) else {
            return Ok(None);
        };
        match stop {
            Stop::Fault => {
                let fault_sepc = task.tf.sepc;
                match service_fault(rig, tcb, task.loaded.vspace, stats, ledger, cache) {
                    Action::Resumed { pa, va, hit } => {
                        let resume_sepc = task.tf.sepc;
                        let mut w = PlatformWriter(platform);
                        // Dòng của client A giữ **nguyên** khuôn cũ (KT-472/KT-711 vẫn chấm được);
                        // client B in dòng riêng có `hit`/`backend_reads` để chứng minh lượt hit.
                        if name == "demand" && !hit {
                            let _ = writeln!(
                                w,
                                "# pager: demand map name={name} va=0x{:x} pa=0x{:x} flags=rw_user sepc_fault=0x{:x} sepc_resume=0x{:x} same={} reply=ok",
                                va,
                                pa,
                                fault_sepc,
                                resume_sepc,
                                u8::from(fault_sepc == resume_sepc)
                            );
                        } else {
                            let _ = writeln!(
                                w,
                                "# pager: share map name={name} va=0x{:x} pa=0x{:x} flags=rw_user hit={} backend_reads={} sepc_fault=0x{:x} sepc_resume=0x{:x} same={} reply=ok",
                                va,
                                pa,
                                u8::from(hit),
                                stats.backend_reads,
                                fault_sepc,
                                resume_sepc,
                                u8::from(fault_sepc == resume_sepc)
                            );
                        }
                    }
                    Action::Killed => {
                        let state = core_bridge::with_machine(|m| {
                            m.tcb_state(tcb)
                                .ok()
                                .map(user_run::tcb_state_name)
                                .unwrap_or("none")
                        });
                        let mut w = PlatformWriter(platform);
                        let _ = writeln!(
                            w,
                            "# pager: kill name={name} pid={} va=0x0 state={} kernel_alive=1",
                            tcb, state
                        );
                        task.exited = true;
                        return Ok(Some(Stop::Fault));
                    }
                    Action::Failed(why) => return Err(why),
                }
            }
            Stop::Exit { .. } | Stop::Halt { .. } => return Ok(Some(stop)),
            Stop::Yield | Stop::Blocked(_) | Stop::Preempt => {}
        }
    }
    Err("vuot tran luot chay (MAX_TURNS)")
}

/// Runtime của ảnh `product-pager`: boot sạch → bốn tác vụ U-mode → evidence → halt(0).
pub fn run(platform: &Riscv64Virt, load_untyped: CapId, core_untyped: ObjId) -> ! {
    if !user::init_syscall_stacks() {
        fail(platform, "khong cap duoc stack syscall per-hart");
    }
    let rig = build_rig(platform, core_untyped);
    let mut demand = load_app(platform, load_untyped, DEMAND_ELF, SLOT_DEMAND, "demand");
    let mut share = load_app(platform, load_untyped, SHARE_ELF, SLOT_SHARE, "share");
    let mut kill = load_app(platform, load_untyped, KILL_ELF, SLOT_KILL, "kill");
    let mut live = load_app(platform, load_untyped, LIVE_ELF, SLOT_LIVE, "live");
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: image=product pager=1 demand_va=0x{:x} magic=0x{:x} apps=4 max_turns={}",
            DEMAND_VA, DEMAND_MAGIC, MAX_TURNS
        );
    }
    user::enable_multitask(true);
    // **Bật chính sách**: từ đây fault U-mode đi `inject_fault` → `fault_ep` thay vì PANIC
    // (`on_u_exception` đọc cờ này). Ảnh test không bật ⇒ giữ nguyên chính sách fatal của nó.
    user::set_pager_faults(true);
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(w, "# pager: armed=1 route=core set_pager_faults=1");
    }
    let mut stats = Stats::default();
    let mut ledger = OnceLedger::new();
    let mut cache = PageCache {
        frame: None,
        va: 0,
        pa: 0,
    };

    // ------------------------------- ca (a): demand page fault → Frame.Map + Reply → chạy lại
    let demand_exit = match run_until_end(
        platform,
        &rig,
        &mut demand,
        rig.tcb_obj[T_DEMAND],
        &mut stats,
        &mut ledger,
        &mut cache,
        "demand",
    ) {
        Ok(Some(Stop::Exit { code })) => code,
        Ok(other) => {
            let _ = other;
            fail(platform, "demo demand khong Exit(0)")
        }
        Err(why) => fail(platform, why),
    };
    let demand_fault = drain_fault(&rig);
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: demand exit={} mapped={} fault_after={}",
            demand_exit,
            stats.mapped,
            u8::from(demand_fault.is_some())
        );
    }
    if demand_exit != 0 || stats.mapped != 1 {
        fail(
            platform,
            "ca demand khong dat (exit!=0 hoac khong map dung 1 lan)",
        );
    }
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: demand_fault_resumed=1 va=0x{:x} access=Read reason=NotMapped maps={} exit={}",
            DEMAND_VA, stats.mapped, demand_exit
        );
    }

    // -------------------- ca (a2, KT-711b): client B demand-fault **cùng VA** ⇒ hit page cache
    let pa_a = stats.last_pa.unwrap_or(0);
    let share_exit = match run_until_end(
        platform,
        &rig,
        &mut share,
        rig.tcb_obj[T_SHARE],
        &mut stats,
        &mut ledger,
        &mut cache,
        "share",
    ) {
        Ok(Some(Stop::Exit { code })) => code,
        Ok(_) => fail(platform, "client B khong Exit(0) sau luot hit"),
        Err(why) => fail(platform, why),
    };
    let share_fault = drain_fault(&rig);
    let pa_b = stats.last_pa.unwrap_or(0);
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: share exit={} hit={} pa=0x{:x} fault_after={}",
            share_exit,
            u8::from(stats.last_hit),
            pa_b,
            u8::from(share_fault.is_some())
        );
    }
    // Kiểm **PA thật** sau khi cả hai client thoát: marker A (do A ghi) + marker B (do B ghi) +
    // một word backend không bị sửa. Đây là bằng chứng chia sẻ **cùng Frame**, không phải hai bản.
    {
        let layer = obj::layer();
        let a_seen = layer.read_phys_u64(pa_b + page::A_WORD as u64 * 8);
        let b_seen = layer.read_phys_u64(pa_b + page::B_WORD as u64 * 8);
        let intact = layer.read_phys_u64(pa_b + 100 * 8) == Some(page::word(100));
        let maps = cache
            .frame
            .and_then(|frame| layer.frame_counts(frame).ok())
            .map(|counts| counts.0)
            .unwrap_or(0);
        let same_pa = pa_a != 0 && pa_a == pa_b;
        let read_ok = demand_exit == 0 && share_exit == 0;
        let shared_write = a_seen == Some(page::A_MARKER) && b_seen == Some(page::B_MARKER);
        let multi_ok = same_pa
            && read_ok
            && shared_write
            && intact
            && stats.backend_reads == 1
            && stats.hits == 1
            && stats.frames == 1
            && maps == 2;
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: multi clients=2 same_pa={} pa=0x{:x} backend_reads={} hits={} frames={} maps={} read_ok={} shared_write={} ok={}",
            u8::from(same_pa),
            pa_b,
            stats.backend_reads,
            stats.hits,
            stats.frames,
            maps,
            u8::from(read_ok && intact),
            u8::from(shared_write),
            u8::from(multi_ok)
        );
        if !multi_ok {
            fail(
                platform,
                "ca multi client khong dat (cung PA + mot backend read)",
            );
        }
    }

    // ------------------------------- ca (b): đọc NULL → chỉ tác vụ đó bị kết liễu, OS sống
    let kill_stop = match run_until_end(
        platform,
        &rig,
        &mut kill,
        rig.tcb_obj[T_KILL],
        &mut stats,
        &mut ledger,
        &mut cache,
        "kill",
    ) {
        Ok(stop) => stop,
        Err(why) => fail(platform, why),
    };
    let kill_state = core_bridge::with_machine(|m| {
        m.tcb_state(rig.tcb_obj[T_KILL])
            .ok()
            .map(user_run::tcb_state_name)
            .unwrap_or("none")
    });
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: kill stop={} state={} killed={}",
            u8::from(matches!(kill_stop, Some(Stop::Fault))),
            kill_state,
            stats.killed
        );
    }
    if !matches!(kill_stop, Some(Stop::Fault)) || stats.killed != 1 || kill_state != "Inactive" {
        fail(
            platform,
            "ca kill khong dat (khong ket lieu dung 1 tac vu Inactive)",
        );
    }
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: fault_killed=1 va=0x0 pid={} state={} killed={}",
            rig.tcb_obj[T_KILL], kill_state, stats.killed
        );
    }

    // ------------------------------- OS sống nguyên: tác vụ **khác** chạy tiếp và Exit(0)
    let live_exit = match run_until_end(
        platform,
        &rig,
        &mut live,
        rig.tcb_obj[T_LIVE],
        &mut stats,
        &mut ledger,
        &mut cache,
        "live",
    ) {
        Ok(Some(Stop::Exit { code })) => code,
        Ok(_) => fail(platform, "tac vu live khong Exit(0) sau ca kill"),
        Err(why) => fail(platform, why),
    };
    let live_fault = drain_fault(&rig);
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: live exit={} fault_after={}",
            live_exit,
            u8::from(live_fault.is_some())
        );
    }
    if live_exit != 0 {
        fail(platform, "tac vu live exit != 0 (OS khong song nguyen)");
    }

    // ------------------------------- `KT-713` (N3/T31): sổ "giao đúng một lần" ở **đầu nhận**
    //
    // Bất biến: mỗi `pager.fault(client, va)` có đúng một lần giao Call và đúng một lần xử lý.
    // `queue_after` chốt thêm: cuối boot, hàng gửi `fault_ep` phải **rỗng** — Call còn lại là
    // giao thừa chưa ai nhận (fail-closed, `ok=0`).
    let queue_after =
        core_bridge::with_machine(|m| m.endpoint_send_len(rig.fault_obj).unwrap_or(1));
    let once_ok = ledger.ok() && queue_after == 0;
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: once faults={} delivered={} processed={} duplicates={} clients={} ok={}",
            ledger.faults,
            ledger.delivered,
            ledger.processed,
            ledger.duplicates,
            ledger.clients(),
            u8::from(once_ok)
        );
        if !once_ok {
            let _ = writeln!(
                w,
                "# pager: once detail overflow={} queue_after={}",
                u8::from(ledger.overflow),
                queue_after
            );
        }
    }
    if !once_ok {
        fail(
            platform,
            "bat bien 'pager giao dung mot lan' khong dat (xem '# pager: once')",
        );
    }

    // ------------------------------- tổng kết: đủ ba bằng chứng, rồi thu hồi + halt(0)
    demand.release();
    share.release();
    kill.release();
    live.release();
    let left = obj::layer().counts();
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: summary faults={} demand_mapped={} backend_reads={} hits={} killed={} live_exit={} objects={} caps={}",
            stats.faults,
            stats.mapped,
            stats.backend_reads,
            stats.hits,
            stats.killed,
            live_exit,
            left.objects,
            left.caps
        );
        let _ = writeln!(w, "# pager: ok=1");
        let _ = writeln!(w, "# pager halt: ok=1");
    }
    platform.halt(0)
}
