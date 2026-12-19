// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-74** — `exec(path)`: nạp ELF mới **thay** ảnh hiện tại của tiến trình (K6, thiết kế
//! §10.1 dòng K6 "exec chain" + §4 `SetTls` ở K6).
//!
//! # Vì sao `exec` là **kernel-mediated** (không phải syscall, không phải invocation)
//!
//! ABI hiện tại **không** có đường nào cho U-mode yêu cầu `exec`: `[syscall]` đóng băng 16 số
//! hiệu (`spec/abi.toml` `[frozen].wire_syscalls = true`, D2-15) và `[object].Tcb` **không** có
//! method `Exec` (chỉ `SetTls` 15 là method K6 mới). KT-74 **không** thêm syscall/method
//! (ràng buộc task: *"Không thêm syscall"*), nên `exec` chạy ở **kernel** — cùng tiền lệ
//! **D2-96** ("memsrv POLICY-ONLY, kernel-mediated"): quyết định *exec tiến trình nào sang ảnh
//! nào* là **policy** của procsrv/kernel, cơ chế *nạp ảnh* là phần kernel cài ở đây. Nợ ghi ở
//! `docs/k6-exec.md` §6: mở ABI `Tcb.Exec(path)` khi có VFS thật (path phải đọc từ FS, không
//! phải bảng ảnh nhúng).
//!
//! # Hợp đồng
//!
//! - **Giữ `pid` + `cspace`**: ảnh mới được nạp vào **cùng ô tác vụ** (`pid` = ô bảng dải
//!   `user::load_init_slot`), và TCB **core** của tiến trình **không** bị thay/thu hồi ⇒ CSpace,
//!   cap, `fault_ep`, priority giữ nguyên. `exec` **không** tạo TCB mới.
//! - **Reset**: `entry`/`sepc` = `e_entry` của ELF mới, `sp` = đỉnh stack user, **mọi** thanh
//!   ghi khác = 0, **TLS = 0** (rồi `SetTls` đặt lại nếu cần) — xem
//!   [`crate::user::exec_frame`].
//! - **Giải phóng** VSpace + **mọi** Frame của ảnh cũ (unmap → revoke) ⇒ `objects/frames/caps`
//!   **bằng nhau** trước/sau (`# exec:` in cả ba cặp số).
//! - **Nguyên tử**: mọi kiểm tra/parse ELF và **mọi** đường lỗi của loader đều dọn tài nguyên
//!   vừa cấp (`init_pages::release_with`), và ảnh cũ **chỉ** bị giải phóng **sau khi** ảnh mới
//!   nạp xong ⇒ thất bại ⇒ tiến trình cũ **nguyên vẹn** (cùng `vspace`, `entry`, số đếm).
//!
//! Không `unsafe`: tệp này chỉ gọi object layer + loader (`kernel/vifast-plat-*`, D2-17).

use core::sync::atomic::{AtomicU32, Ordering};

use vifast_core::vm::{MapFlags, ObjCounts, ObjError};
use vifast_core::{CapId, SlotRef};
use vifast_pte::sv39::{PTE_EXEC, PTE_READ, PTE_USER, PTE_WRITE};

use crate::init_pages::{release_with, LoadedInit, MAX_INIT_PAGES};
use crate::obj as aobj;
use crate::static_slot::Scratch;
use crate::user::{self, LoadError};

/// Số ảnh tối đa trong bảng `exec` (bảng nhúng của ảnh test; VFS thật là việc của KT-75+).
pub const MAX_IMAGES: usize = 8;

/// Một ảnh trong bảng: `path` + byte ELF.
#[derive(Clone, Copy)]
pub struct Image {
    /// Đường dẫn logic (`"/b"`, …) — khoá của `exec`.
    pub path: &'static str,
    /// Byte ELF64 riscv64 đã nhúng.
    pub bytes: &'static [u8],
}

impl Image {
    /// Cỡ ảnh (byte) — evidence `# exec:`.
    pub const fn len(&self) -> usize {
        self.bytes.len()
    }

    /// `true` ⇔ ảnh rỗng (không dùng; giữ API đầy đủ của `clippy::len_without_is_empty`).
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// Bảng ảnh **tĩnh** (không `alloc`) — thay cho FS ở K6.
#[derive(Clone, Copy)]
pub struct ImageTable {
    entries: [Option<Image>; MAX_IMAGES],
    count: usize,
}

impl Default for ImageTable {
    fn default() -> Self {
        Self::new()
    }
}

impl ImageTable {
    /// Bảng rỗng.
    pub const fn new() -> Self {
        Self {
            entries: [None; MAX_IMAGES],
            count: 0,
        }
    }

    /// Thêm một ảnh; `false` ⇔ bảng đầy hoặc `path` trùng (không ghi đè im lặng).
    pub fn add(&mut self, path: &'static str, bytes: &'static [u8]) -> bool {
        if self.find(path).is_some() || self.count >= MAX_IMAGES {
            return false;
        }
        self.entries[self.count] = Some(Image { path, bytes });
        self.count += 1;
        true
    }

    /// Số ảnh đã đăng ký.
    pub const fn len(&self) -> usize {
        self.count
    }

    /// `true` ⇔ bảng rỗng.
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Tìm ảnh theo `path`.
    pub fn find(&self, path: &str) -> Option<&Image> {
        self.entries[..self.count]
            .iter()
            .flatten()
            .find(|image| image.path == path)
    }
}

/// Lỗi của `exec` — **không** panic, mọi mã có tên ổn định cho evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecError {
    /// `path` không có trong bảng ảnh (`ENOENT` của exec).
    NotFound,
    /// ELF/loader hỏng — tiến trình cũ **giữ nguyên**.
    Load(LoadError),
}

impl ExecError {
    /// Tên ổn định (evidence `# exec: err=…`).
    pub const fn name(self) -> &'static str {
        match self {
            ExecError::NotFound => "NotFound",
            ExecError::Load(e) => e.name(),
        }
    }
}

/// Ảnh chụp bộ đếm object layer — **cùng** nguồn cho `# exec:` trước/sau mỗi bước.
pub fn counts() -> ObjCounts {
    aobj::layer().counts()
}

/// Kết quả một lần `exec` (đủ số cho TAP, không cấp phát).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExecReport {
    /// Ô tác vụ (= `pid` quan sát được) — **phải** không đổi qua `exec`.
    pub pid: u32,
    /// TCB core của tiến trình — **không** đổi (giữ CSpace/cap).
    pub tcb: u32,
    /// VSpace **cũ** (bị giải phóng) và **mới** (đang chạy) — cap id của object layer.
    pub old_vspace: u32,
    /// VSpace mới.
    pub new_vspace: u32,
    /// Entry cũ → entry mới (đọc từ ELF thật, không phải hằng).
    pub old_entry: u64,
    /// Entry mới.
    pub new_entry: u64,
    /// Số Frame thu hồi được của ảnh cũ (`revoke` thành công).
    pub freed_frames: usize,
    /// Số trang của ảnh mới.
    pub new_pages: usize,
    /// Bộ đếm trước/sau — `objects/frames/caps` **phải** bằng nhau (không rò).
    pub before: ObjCounts,
    /// Bộ đếm sau.
    pub after: ObjCounts,
    /// Số lần `exec` **thành công** trên ảnh này (bộ đếm một chiều).
    pub execs: u32,
    /// `true` ⇔ object layer tự kiểm bất biến sau bước này.
    pub check_ok: bool,
}

impl ExecReport {
    /// `frames` **không** đổi (không rò Frame).
    pub(crate) fn frames_same(&self) -> bool {
        self.before.frames == self.after.frames
    }

    /// `objects` **không** đổi.
    pub(crate) fn objects_same(&self) -> bool {
        self.before.objects == self.after.objects
    }

    /// `caps` **không** đổi.
    pub(crate) fn caps_same(&self) -> bool {
        self.before.caps == self.after.caps
    }

    /// `true` ⇔ **cả ba** bộ đếm bằng nhau **và** object layer tự kiểm ĐẠT.
    pub fn no_leak(&self) -> bool {
        self.frames_same() && self.objects_same() && self.caps_same() && self.check_ok
    }

    /// Frame **được tái dùng**: phần Frame ảnh cũ trả lại mà ảnh mới đã lấy (D2-106 — công
    /// thức `recycled = freed - (after.frames - before.frames)`; khi không rò thì bằng `freed`).
    pub fn recycled(&self) -> usize {
        self.freed_frames
            .saturating_sub(self.after.frames.saturating_sub(self.before.frames))
    }
}

/// Bộ đếm `exec` **một chiều** của toàn ảnh (TAP `# exec:` đọc) — không phải ABI.
static EXECS: AtomicU32 = AtomicU32::new(0);

/// Số lần `exec` thành công kể từ khi boot (bộ đếm một chiều — không giảm khi lỗi).
pub fn exec_total() -> u32 {
    EXECS.load(Ordering::Relaxed)
}

/// `exec(path)` trên tiến trình `cur` (ô tác vụ `pid`).
///
/// Thứ tự **bắt buộc** (nguyên tử):
/// 1. tra `path` (không có ⇒ `NotFound`, **không** chạm gì);
/// 2. nạp ELF mới vào VSpace **mới** (lỗi ⇒ `Load`, loader đã tự dọn, tiến trình cũ nguyên);
/// 3. **đặt TLS = 0** trong TCB core (reset — `SetTls` sau đó đặt giá trị mới);
/// 4. giải phóng VSpace + Frame của ảnh **cũ**;
/// 5. hoán đổi `*cur = new`;
/// 6. đo lại bộ đếm + `check_objmem` ⇒ `ExecReport`.
///
/// `untyped` là cap Untyped cấp Frame/PageTable/VSpace (cùng nguồn với lần nạp đầu).
///
/// **`KT-417k`** — **không** nhận `&mut Machine`: mọi bước dùng object layer/core đều tự lấy
/// khoá **tuần tự** (`with_machine`/`aobj::layer()`), nên hàm này **phải** gọi từ **ngoài**
/// `with_machine` — gọi trong khoá là **deadlock** (`IrqMcsLock` không re-entrant; đo được ở lần
/// boot đầu của `ktest-exec` trước bản vá này).
pub fn exec(
    table: &ImageTable,
    cur: &mut LoadedInit,
    pid: usize,
    path: &str,
    untyped: CapId,
    tcb: SlotRef,
) -> Result<ExecReport, ExecError> {
    // (1) Tra path **trước** mọi thao tác — đây là phần "không nửa vời" rẻ nhất.
    let image = table.find(path).ok_or(ExecError::NotFound)?;
    exec_bytes(image.bytes, cur, pid, untyped, tcb)
}

/// **KT-347** — `exec` trên **byte ELF** đọc từ FS (thay bảng ảnh nhúng của [`exec`]).
///
/// Cùng **nguyên tử** và cùng thứ tự 6 bước với [`exec`]; khác duy nhất nguồn byte: caller đọc
/// tệp vào buffer (API `proc_fs::read_file`) rồi truyền lát cắt. `bytes` **không** cần `'static`
/// (buffer scratch của kernel), nên không phải nhúng ELF vào ảnh.
pub(crate) fn exec_bytes(
    bytes: &[u8],
    cur: &mut LoadedInit,
    pid: usize,
    untyped: CapId,
    tcb: SlotRef,
) -> Result<ExecReport, ExecError> {
    exec_bytes_with_stack(bytes, cur, pid, untyped, tcb, user::USER_STACK_PAGES)
}

/// **`KT-433`** — ảnh **cũ** đã **gỡ mapping** nhưng **giữ Frame** để rollback.
///
/// `MAX_MAPPINGS` là ngân sách của **cả ảnh** (một bảng `VmTables`), không phải của một VSpace.
/// Trước `KT-433`, `exec` nạp ảnh mới **trong khi** ảnh cũ còn giữ đủ mapping (để giữ hợp đồng
/// "lỗi ⇒ ảnh cũ nguyên vẹn") ⇒ đỉnh cấp phát = `mappings(ảnh cũ) + mappings(ảnh mới)`; đo được
/// trên ảnh `product-all`: `mappings=50` lúc `run` ⇒ ảnh mới chỉ còn **14** ô (12 trang ảnh +
/// stack 1 + IPC 1). Nay thứ tự là: hoạch định (parse + đếm trang) → kiểm ngân sách → gỡ mapping
/// ảnh cũ (**Frame vẫn sống**) → nạp ảnh mới → lỗi ⇒ **map lại** ảnh cũ rồi mới trả `Err`.
///
/// Cờ quyền của từng trang đọc lại từ **PTE thật** (`walk`) trước khi gỡ: [`InitPages`] chỉ giữ
/// `(VA, cap Frame)`, và bịa cờ lúc rollback sẽ làm ảnh cũ chạy sai quyền (text mất `X`).
///
/// [`InitPages`]: crate::init_pages::InitPages
struct Detached {
    /// VSpace của ảnh cũ (**không** thu hồi — rollback map lại vào đây).
    vspace: CapId,
    /// `(VA, cap Frame, cờ quyền)` của từng trang ảnh cũ.
    pages: [(u64, CapId, MapFlags); MAX_INIT_PAGES],
    /// Số phần tử có nghĩa của [`Self::pages`].
    count: usize,
}

impl Detached {
    /// **`KT-892`** (`DM-21b`) — trạng thái rỗng **const** cho `static Scratch<Detached>`.
    ///
    /// `pages` giữ cờ an toàn nhất (`RW_NX_USER`, không `X`) — giá trị khởi tạo của mảng chưa
    /// dùng; `count = 0` là độ dài có nghĩa duy nhất [`reattach_old`] đọc. Có bit khác 0 ⇒
    /// static nằm `.data` (~2.320 B @96 / 3.856 B @160), không phải `.bss`.
    pub(crate) const fn empty() -> Self {
        Self {
            vspace: 0,
            pages: [(0, 0, MapFlags::RW_NX_USER); MAX_INIT_PAGES],
            count: 0,
        }
    }
}

/// **`KT-892`** (`DM-21b`) — ô **static** cho ảnh cũ đã gỡ mapping (`Detached`) trên đường
/// `exec`. Trước đây là local 2.320/3.856 B trong `exec_bytes_with_stack` (inline vào
/// `proc_exec::run`/`proc_rt::run`). Bất biến `Scratch`: một người dùng tuần tự trên BSP, không
/// gọi `exec` lồng; `reattach_old`/`detach_old` dùng **một** borrow trong lượt.
static DETACHED: Scratch<Detached> = Scratch::new(Detached::empty());

/// **`KT-892`** (`DM-21b`) — ô **static** cho ảnh mới của `exec` (`LoadedInit` 1.256/2.024 B);
/// loader ghi **tại chỗ** (`load_init_slot_with_stack_into`), sau khi `release` ảnh cũ thì
/// `cur.copy_from(&FRESH)` — không `let fresh = …` trên stack.
static FRESH: Scratch<LoadedInit> = Scratch::new(LoadedInit::empty());

/// Cờ quyền đọc từ bit thô của PTE leaf (Sv39 không có bit Device — ảnh `exec` không map MMIO).
fn flags_of_raw(raw: u64) -> MapFlags {
    MapFlags {
        read: raw & PTE_READ != 0,
        write: raw & PTE_WRITE != 0,
        exec: raw & PTE_EXEC != 0,
        user: raw & PTE_USER != 0,
        device: false,
    }
}

/// **`KT-433`** — gỡ **mọi** mapping của ảnh cũ (giữ Frame + VSpace) để nhả ô `MAX_MAPPINGS`.
///
/// **`KT-892`** — ghi **tại chỗ** vào `out` (ô static [`DETACHED`]), không trả `Detached` theo
/// giá trị.
fn detach_old(layer: &aobj::ObjectLayer, cur: &LoadedInit, out: &mut Detached) {
    out.vspace = cur.vspace;
    out.count = 0;
    let mut index = 0;
    while index < cur.pages.len() {
        let va = cur.pages.va(index);
        // Đọc cờ **trước** khi gỡ: sau `unmap` PTE đã mất, không còn nguồn để rollback đúng quyền.
        let flags = match layer.walk(cur.vspace, va) {
            Ok(walk) if walk.valid && walk.leaf => flags_of_raw(walk.raw),
            // PTE đi lại được (ảnh đang chạy) — `Err` chỉ xảy ra với VA chưa map; giữ cờ an toàn
            // nhất (RW, **không** X) để rollback không bao giờ nới quyền thực thi.
            _ => MapFlags::RW_NX_USER,
        };
        out.pages[index] = (va, cur.pages.cap(index), flags);
        let _ = layer.unmap(cur.vspace, va);
        // Bảng flush chỉ 16 ô: xả ngay sau mỗi trang (cùng lý do `release_with`).
        let _ = layer.drain_flushes(aobj::run_flush);
        index += 1;
    }
    out.count = cur.pages.len();
}

/// **`KT-433`** — map **lại** ảnh cũ (rollback khi ảnh mới nạp hỏng): `true` ⇔ mọi trang về chỗ.
fn reattach_old(layer: &aobj::ObjectLayer, detached: &Detached) -> bool {
    let mut all = true;
    let mut index = 0;
    while index < detached.count {
        let (va, cap, flags) = detached.pages[index];
        if layer.map(detached.vspace, va, cap, flags).is_err() {
            all = false;
        }
        let _ = layer.drain_flushes(aobj::run_flush);
        index += 1;
    }
    all
}

/// **`KT-433`** — số ô `MAX_MAPPINGS` mà ảnh mới sẽ chiếm: **mỗi trang** (segment + stack + IPC
/// buffer) một ô. Parse **không** cấp phát gì; lỗi hình dạng ELF trả **trước** khi chạm ảnh cũ
/// (giữ nguyên đường "path/ELF sai ⇒ ảnh cũ nguyên vẹn" của `KT-74`).
fn planned_mappings(bytes: &[u8], stack_pages: usize) -> Result<usize, LoadError> {
    let image = vifast_elf::parse(bytes, user::EM_RISCV, user::USER_BASE, user::USER_TOP)
        .map_err(LoadError::Elf)?;
    let max_stack = (user::USER_STACK_BYTES / 4096) as usize;
    let stack = stack_pages.clamp(1, max_stack);
    let mut pages = 0usize;
    for segment in image.segments() {
        pages += segment.page_count();
    }
    // +1 = trang IPC buffer của loader (`KT-67b`).
    Ok(pages + stack + 1)
}

/// **`KT-422c`** — như [`exec_bytes`] nhưng chọn **số trang stack** của ảnh mới.
///
/// Ảnh `product-all` đã tiêu gần hết **ngân sách mapping 64** (shell + fs U-mode giữ VSpace sống
/// suốt phiên); con của `exec` chỉ cần in/exit ⇒ 1 trang. Không nới ngưỡng: chọn **ít** hơn mặc
/// định, không đụng `USER_STACK_PAGES`/`MAX_MAPPINGS`.
pub fn exec_bytes_with_stack(
    bytes: &[u8],
    cur: &mut LoadedInit,
    pid: usize,
    untyped: CapId,
    tcb: SlotRef,
    stack_pages: usize,
) -> Result<ExecReport, ExecError> {
    let before = counts();
    let old_vspace = cur.vspace;
    let old_entry = cur.entry;
    // (1) **`KT-433`** — hoạch định: parse + đếm trang **không** cấp gì. Ảnh hỏng vẫn rơi vào
    //     `Load` **trước** khi ảnh cũ bị chạm (giữ nguyên hợp đồng `KT-74`).
    let planned = planned_mappings(bytes, stack_pages).map_err(ExecError::Load)?;
    // (2) **`KT-433`** — kiểm ngân sách mapping **trước** khi gỡ ảnh cũ: sau khi trả trang cũ,
    //     còn `dư + trang_cũ` ô. Không đủ ⇒ `NotEnoughMemory` **có tên**, ảnh cũ **chưa** bị
    //     chạm (không đi qua cửa sổ rollback).
    let layer = aobj::layer();
    let live = before.mappings;
    // **`KT-449`** — ngân sách mapping là của **bảng VM của profile** (`S::Vm`): Mission 64
    // (`vm::MAX_MAPPINGS` cũ), General 256 (`GENERAL_MAX_MAPPINGS`). Cùng một định nghĩa với
    // `KernelStore` của `core_bridge::KernelMachine` — không chép số thứ hai.
    #[cfg(feature = "profile-general")]
    let capacity = vifast_core::store::GENERAL_MAX_MAPPINGS;
    #[cfg(not(feature = "profile-general"))]
    let capacity = vifast_core::vm::MAX_MAPPINGS;
    if planned > capacity.saturating_sub(live) + cur.pages.len() {
        return Err(ExecError::Load(LoadError::Obj(ObjError::NotEnoughMemory)));
    }
    // (3) Nạp ảnh mới (atomic: lỗi ⇒ ảnh cũ **map lại** nguyên vẹn; loader đã trả mọi thứ nó
    //     cấp). **Nguyên tử (D3, reviewer KT-74)**: loader `reset()` bảng dải VA của ô này
    //     **trước** khi ảnh mới chắc nạp được; lỗi **muộn** (Ob/Physmap/Image) sẽ để ảnh cũ chạy
    //     với bảng dải rác nếu không khôi phục ⇒ chụp trước, trả lại đúng bảng cũ khi lỗi.
    let saved_ranges = user::ranges_save();
    // (3a) **`KT-433`** — nhả mapping ảnh cũ **trước** (Frame + VSpace còn sống):
    //     đỉnh cấp phát không còn là tổng hai ảnh.
    // **`KT-892`** — `Detached` + ảnh mới nằm ở static [`DETACHED`]/[`FRESH`] (không stack).
    let detached = DETACHED.borrow_mut();
    detach_old(&layer, cur, &mut *detached);
    let fresh = FRESH.borrow_mut();
    match user::load_init_slot_with_stack_into(bytes, untyped, pid, stack_pages, &mut *fresh) {
        Ok(()) => {}
        Err(e) => {
            // (3b) Rollback: map lại **đúng** VA + quyền của ảnh cũ rồi báo lỗi có tên.
            let restored = reattach_old(&layer, detached);
            user::ranges_restore(&saved_ranges);
            if !restored {
                // Ảnh cũ không về nguyên vẹn ⇒ **không** giả vờ thành công: trả `Obj` = lỗi
                // cấu trúc có tên (caller in mã), để không ai chạy tiếp một tiến trình nửa ảnh.
                return Err(ExecError::Load(LoadError::Obj(ObjError::Corrupt)));
            }
            return Err(ExecError::Load(e));
        }
    }
    // (4) TLS reset — `exec` tạo **ngữ cảnh mới**, TLS cũ không được rò sang ảnh mới. TCB core
    //     không có (ảnh không dựng core) thì bỏ qua: phần ảnh vẫn đúng, TLS coi như chưa đặt.
    //     **`KT-417k`**: một lượt khoá **riêng** (không lồng) — caller không còn giữ `&mut Machine`.
    let _ = crate::core_bridge::with_machine(|m| m.tcb_set_tls(tcb, 0));
    // (5) Giải phóng ảnh cũ **sau khi** ảnh mới đã nạp xong (cùng `m` đang giữ — D2-83).
    //     Trang đã gỡ mapping ở (3a) ⇒ `unmap` ở đây chỉ trả lỗi đã bỏ qua; `revoke` vẫn thu hồi
    //     đúng Frame (nhờ vậy `freed_frames` giữ nguyên nghĩa "Frame thật sự trả lại").
    let freed_frames = release_with(layer, cur.vspace, &cur.pages);
    // (6) Hoán đổi — **`KT-892`**: chép **tại chỗ** từ `FRESH` (đích `cur` là `task.loaded`
    //     hoặc `LoadedInit` của caller), không `*cur = fresh` (sret/memcpy 1.256/2.024 B).
    cur.copy_from(fresh);
    // (7) Đo lại + tự kiểm object layer.
    let after = counts();
    let check_ok = aobj::layer().check_objmem().is_ok();
    let execs = EXECS.fetch_add(1, Ordering::Relaxed) + 1;
    Ok(ExecReport {
        pid: pid as u32,
        tcb: u32::try_from(tcb.slot).unwrap_or(0),
        old_vspace,
        new_vspace: cur.vspace,
        old_entry,
        new_entry: cur.entry,
        freed_frames,
        new_pages: cur.pages.len(),
        before,
        after,
        execs,
        check_ok,
    })
}
