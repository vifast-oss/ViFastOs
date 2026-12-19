// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-69** — danh sách trang của một chương trình U-mode + `LoadedInit::release`.
//!
//! Tách khỏi [`crate::user`] để giữ R1 (≤ 1.500 dòng/tệp). Không đổi ngữ nghĩa nạp: mỗi trang
//! (segment/stack/IPC buffer) được ghi lại `(VA, CapId)` để `release` **gỡ mapping rồi thu hồi
//! Frame** — cần cho ảnh test vì object layer chỉ 64 KiB/`MAX_OBJECTS = 96`, và các pha KT-69
//! (IDL + ring) cần chỗ cho hai chương trình mới sau KT-67a/67b/68.
use vifast_core::CapId;

use crate::obj as aobj;

/// Danh sách trang đã map của một chương trình (VA + cap Frame).
#[derive(Clone, Copy, Debug)]
pub struct InitPages {
    vas: [u64; MAX_INIT_PAGES],
    caps: [CapId; MAX_INIT_PAGES],
    count: usize,
}

impl Default for InitPages {
    fn default() -> Self {
        Self::new()
    }
}

impl InitPages {
    /// Danh sách rỗng.
    pub const fn new() -> Self {
        Self {
            vas: [0; MAX_INIT_PAGES],
            caps: [0; MAX_INIT_PAGES],
            count: 0,
        }
    }

    /// Ghi một trang; `false` ⇔ vượt [`MAX_INIT_PAGES`] (loader trả `LoadError::Image`).
    pub fn push(&mut self, va: u64, cap: CapId) -> bool {
        if self.count >= MAX_INIT_PAGES {
            return false;
        }
        self.vas[self.count] = va;
        self.caps[self.count] = cap;
        self.count += 1;
        true
    }

    /// Số trang đã ghi.
    pub const fn len(&self) -> usize {
        self.count
    }

    /// `true` ⇔ chưa có trang nào.
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// VA của trang thứ `index`.
    pub fn va(&self, index: usize) -> u64 {
        self.vas[index]
    }

    /// Cap Frame của trang thứ `index`.
    pub fn cap(&self, index: usize) -> CapId {
        self.caps[index]
    }

    /// **`KT-892`** (`DM-21b`) — đưa danh sách về rỗng **tại chỗ** (giữ nguyên bộ nhớ đã cấp).
    ///
    /// Dùng cho ô scratch/static tái dùng: `len = 0` là trạng thái rỗng duy nhất mà
    /// [`release_with`] đọc (`0..len`), nên không có cap 0 rác nào bị `revoke`.
    pub fn reset(&mut self) {
        self.count = 0;
    }

    /// **`KT-892`** (`DM-21b`) — chép **nội dung có nghĩa** (`len` phần tử) từ `other` tại chỗ.
    ///
    /// Không tạo bản sao tạm trên stack: đích là ô static/scratch, nguồn là ô static/scratch.
    pub fn copy_from(&mut self, other: &Self) {
        let count = other.count;
        self.vas[..count].copy_from_slice(&other.vas[..count]);
        self.caps[..count].copy_from_slice(&other.caps[..count]);
        self.count = count;
    }
}

/// Số trang tối đa một chương trình U-mode dùng (3-4 segment + 8 stack + 1 IPC buffer).
/// **KT-831** (DM-02/U3-4): nâng 32→96 vì `termsrv_desktop.elf` nhúng guest gateway
/// (ui-proto + gateway-core + uigw-guest, heap 128 KiB) cần ~84 trang.
///
/// **`KT-888`** (`DM-21`, `D2-395`) — **profile-gated** `96 → 160 [TK]`: ảnh `profile-general`
/// (`product-general`/`product-smp`/`product-desktop`) nhận **160** trang (sau `KT-892` stack
/// boot còn biên 28.312/49.152 B @160), còn ảnh Mission/`product-all` (không `profile-general`)
/// **giữ 96** ⇒ 0 đổi byte/trang ảnh cũ. Vượt cap vẫn fail-closed: [`InitPages::push`] trả
/// `false` ⇒ `LoadError::Image` (không panic). Ratchet `<used>/<cap>` nằm trong
/// `kernel/vifast-kbin-riscv64/build_desktop.rs` (host side) cho `termsrv_desktop.elf`.
#[cfg(feature = "profile-general")]
pub const MAX_INIT_PAGES: usize = 160;
/// Ảnh **không** `profile-general` (`product-all` Mission): giữ nguyên 96 trang như `KT-831`.
#[cfg(not(feature = "profile-general"))]
pub const MAX_INIT_PAGES: usize = 96;

/// Kết quả nạp `init` — địa chỉ/cờ **thật** của lần boot này.
#[derive(Clone, Copy, Debug)]
pub struct LoadedInit {
    /// Cap VSpace của user process.
    pub vspace: CapId,
    /// PA root page table.
    pub root: u64,
    /// ASID nhãn của VSpace.
    pub asid: u16,
    /// Entry point (`e_entry`).
    pub entry: u64,
    /// Số `PT_LOAD` đã map.
    pub segments: usize,
    /// Số trang segment executable.
    pub text_pages: usize,
    /// Số trang segment chỉ đọc.
    pub ro_pages: usize,
    /// Số trang segment ghi được.
    pub data_pages: usize,
    /// Số trang stack user.
    pub stack_pages: usize,
    /// Cuối vùng ảnh ELF (đã làm tròn trang).
    pub image_end: u64,
    /// Đáy trang guard dưới stack.
    pub stack_guard: u64,
    /// `check_objmem` ĐẠT sau khi nạp.
    pub check_ok: bool,
    /// Số trang leaf có **đồng thời** `W` và `X` (phải 0 — W^X đi lại bằng PTE thật).
    pub wx_pages: usize,
    /// Cờ leaf khớp quyền segment (`R|X` text, `R` rodata, `R|W` data, `U` mọi leaf user).
    pub flags_ok: bool,
    /// Nửa cao (kernel high alias + physmap) **không** map trong VSpace user.
    pub high_half_unmapped: bool,
    /// Trang guard ngay dưới stack user **không** map (walk invalid).
    pub guard_unmapped: bool,
    /// Các trang đã map (KT-69: để `release` gỡ mapping trước khi trả Frame).
    pub pages: InitPages,
}

impl LoadedInit {
    /// **`KT-892`** (`DM-21b`) — trạng thái rỗng **const** cho `static Scratch<LoadedInit>`.
    ///
    /// Mọi trường 0 ⇒ `.bss`; `release()` trên giá trị rỗng không `unmap`/`revoke` gì
    /// (`pages.len() == 0`) — `vspace = 0` là cap không hợp lệ, `revoke` bỏ qua lỗi.
    pub const fn empty() -> Self {
        Self {
            vspace: 0,
            root: 0,
            asid: 0,
            entry: 0,
            segments: 0,
            text_pages: 0,
            ro_pages: 0,
            data_pages: 0,
            stack_pages: 0,
            image_end: 0,
            stack_guard: 0,
            check_ok: false,
            wx_pages: 0,
            flags_ok: false,
            high_half_unmapped: false,
            guard_unmapped: false,
            pages: InitPages::new(),
        }
    }

    /// **`KT-892`** (`DM-21b`) — về rỗng **tại chỗ**: mọi cờ/scalar = 0/false, `pages` rỗng.
    ///
    /// Trạng thái này để loader `_into` ghi lại (và để `release()` trên ô chưa dùng không
    /// `revoke` cap 0 rác).
    pub fn reset(&mut self) {
        self.vspace = 0;
        self.root = 0;
        self.asid = 0;
        self.entry = 0;
        self.segments = 0;
        self.text_pages = 0;
        self.ro_pages = 0;
        self.data_pages = 0;
        self.stack_pages = 0;
        self.image_end = 0;
        self.stack_guard = 0;
        self.check_ok = false;
        self.wx_pages = 0;
        self.flags_ok = false;
        self.high_half_unmapped = false;
        self.guard_unmapped = false;
        self.pages.reset();
    }

    /// **`KT-892`** (`DM-21b`) — chép **tại chỗ** từ `other` (sau khi ảnh cũ đã `release`).
    pub fn copy_from(&mut self, other: &Self) {
        self.vspace = other.vspace;
        self.root = other.root;
        self.asid = other.asid;
        self.entry = other.entry;
        self.segments = other.segments;
        self.text_pages = other.text_pages;
        self.ro_pages = other.ro_pages;
        self.data_pages = other.data_pages;
        self.stack_pages = other.stack_pages;
        self.image_end = other.image_end;
        self.stack_guard = other.stack_guard;
        self.check_ok = other.check_ok;
        self.wx_pages = other.wx_pages;
        self.flags_ok = other.flags_ok;
        self.high_half_unmapped = other.high_half_unmapped;
        self.guard_unmapped = other.guard_unmapped;
        self.pages.copy_from(&other.pages);
    }

    /// Trả **mọi** Frame + PageTable + VSpace của chương trình về object layer (KT-69).
    ///
    /// Gọi **sau** khi đã đo xong mọi TAP của pha: object layer chỉ 64 KiB/`MAX_OBJECTS = 96`,
    /// các pha sau (ring) cần chỗ cho hai chương trình mới. `unmap` trước `revoke` vì `revoke`
    /// Frame còn mapping ⇒ `HasChildren`. Không đổi kết quả TAP nào (chỉ dọn tài nguyên).
    pub fn release(&self) {
        release_pages(self.vspace, &self.pages);
    }
}

/// **KT-157** — map `stack_pages` trang stack user (RW NX) sát `USER_STACK_TOP`; trả số trang đã
/// map. Trang guard ngay dưới **không** map. Tách khỏi `user.rs` để giữ R1 (≤ 1.500 dòng/tệp).
///
/// `stack_pages` được kẹp vào `[1, USER_STACK_BYTES/4096]`; `0`/quá lớn ⇒ dùng mặc định 8 trang.
#[cfg(feature = "user")]
pub fn map_user_stack(
    m: aobj::ObjectLayer,
    vspace: CapId,
    untyped: CapId,
    stack_pages: usize,
    init_pages: &mut InitPages,
) -> Result<usize, crate::user::LoadError> {
    use crate::user::{loading_ranges, write_page, LoadError, USER_STACK_BYTES, USER_STACK_TOP};
    use vifast_core::vm::{MapFlags, ObjKind};

    let max_pages = (USER_STACK_BYTES / 4096) as usize;
    let stack_pages = stack_pages.clamp(1, max_pages);
    let stack_bottom = USER_STACK_TOP - (stack_pages as u64) * 4096;
    let mut mapped = 0usize;
    let mut stack_va = stack_bottom;
    while stack_va < USER_STACK_TOP {
        let frame = m
            .retype(untyped, ObjKind::Frame, 12)
            .map_err(LoadError::Obj)?;
        let pa = m.frame_pa(frame).map_err(LoadError::Obj)?;
        if !write_page(pa, &[]) {
            return Err(LoadError::Physmap);
        }
        m.map(vspace, stack_va, frame, MapFlags::RW_NX_USER)
            .map_err(LoadError::Obj)?;
        if !init_pages.push(stack_va, frame) {
            return Err(LoadError::Image);
        }
        if mapped == 0 && !loading_ranges().push(stack_bottom, USER_STACK_TOP) {
            return Err(LoadError::Image);
        }
        mapped += 1;
        stack_va += 4096;
    }
    Ok(mapped)
}

/// **KT-74** — giải phóng `pages` + VSpace `vspace` (dùng chung cho [`LoadedInit::release`] và
/// đường **thất bại** của loader: `exec` hỏng phải **không** để lại Frame/VSpace mồ côi).
///
/// Trả về số Frame thật sự được thu hồi (`revoke` Frame thành công) — evidence `# exec:` đếm
/// `freed=`; VSpace thu hồi riêng.
pub(crate) fn release_pages(vspace: CapId, pages: &InitPages) -> usize {
    release_with(aobj::layer(), vspace, pages)
}

/// Như [`release_pages`] nhưng dùng **`m` đang có** — loader đang giữ `&mut Machine` nên không
/// được gọi `aobj::layer()` lần hai (hai `&mut` cùng lúc trên một static).
pub(crate) fn release_with(m: aobj::ObjectLayer, vspace: CapId, pages: &InitPages) -> usize {
    let mut freed = 0usize;
    let mut index = 0;
    while index < pages.len() {
        let _ = m.unmap(vspace, pages.va(index));
        // Bảng flush chỉ 16 slot: xả ngay sau mỗi unmap (không xả ⇒ `NoSlots` ở lần release
        // sau và Frame không được trả).
        let _ = m.drain_flushes(aobj::run_flush);
        if m.revoke(pages.cap(index)).is_ok() {
            freed += 1;
        }
        index += 1;
    }
    let _ = m.revoke(vspace);
    let _ = m.drain_flushes(aobj::run_flush);
    freed
}
