// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`alloc`** — PAL cấp phát của U-mode trên [`PageSource`] (nguồn trang đã map).
//!
//! # Hai tầng, đúng `KT-420`/`KT-424c`
//!
//! | Tầng | Ở đâu | Vai trò |
//! |---|---|---|
//! | [`Heap`] | module này | chia trang thành khối căn lề trên [`PageArena`] (số học **an toàn**, 0 `unsafe`), đếm cấp phát/OOM |
//! | [`FrameArenaPages`] | module này | cầu `vifast_alloc::FrameArena` (sổ cái **PA window** của K6) → [`PageSource`] (VA của cửa sổ đã map) + **trả lại** trang |
//! | `#[global_allocator]` | `vifast_rt::BumpAlloc` (shim) | đường cấp phát **thật** của ảnh PoC (`Vec`/`String`) — `unsafe` nằm trong danh sách đóng D2-17/D2-253 |
//!
//! # Vì sao PAL **không** tự làm `#[global_allocator]`
//!
//! `GlobalAlloc::alloc` là một phương thức `unsafe`; thêm một shim thứ hai là thêm `unsafe` ngoài danh sách
//! đóng ⇒ **cấm** ở `KT-424c` ("nếu PAL buộc `unsafe` cho allocator: báo Lead trước"). Vì vậy
//! PAL giữ phần **kiểm được bằng mã an toàn** (kế toán cấp/thu hồi/OOM trên `PageSource`) còn
//! đường `Vec`/`String` của PoC vẫn đi `vifast_rt::BumpAlloc`. Khi `KT-424` duyệt mở `unsafe`,
//! [`Heap`] đã đúng hình dạng để bọc thành `GlobalAlloc`.
//!
//! # `FrameArenaPages` — nguồn trang thật của đường tiến tới `std`
//!
//! `vifast_alloc::FrameArena` là sổ cái **byte** của cửa sổ Untyped (K6/D2-66): cấp Frame 4 KiB
//! theo `(base, off)`, trả lại được, có [`FrameArena::check_accounting`] chứng minh **không byte
//! nào bị bỏ quên**. [`FrameArenaPages`] dịch `off` → VA trong cửa sổ **đã map** của tiến trình
//! (`va_base`), nên `PageArena`/`Heap` dùng được mà không cần biết PA.
//!
//! **Giới hạn có chủ ý**: chỉ cấp **một trang/lần** (`alloc_pages(n)` với `n > 1` trả `None`).
//! Dải nhiều trang liền cần `FrameArena` cấp liền thật; hôm nay chưa có cửa sổ Untyped trong ảnh
//! ứng dụng ⇒ fail-closed thay vì hứa. `KT-424` mở khi `ram_untyped` được cấp cho app.

use vifast_alloc::{AllocError as FrameArenaError, Frame as ArenaFrame, FrameArena};

/// Nguồn trang + arena + cỡ trang: **bản PAL-local** của `vifast_user_abi::page`.
///
/// Không `pub use` thẳng module gated của `vifast-urt`: khi crate này được build làm dependency
/// trong workspace `v2/user` (host test không có `--cfg rt_alloc`), module đó **không tồn tại**
/// (`E0432`). Bản sao tối thiểu + lý do ở đầu tệp `src/page.rs` (module private, không re-export).
pub use crate::page::{ArenaState, PageArena, PageSource, StaticPages, PAGE_SIZE};

/// Trần số trang một [`FrameArenaPages`] theo dõi (bảng tĩnh, không cấp phát động).
pub const MAX_TRACKED: usize = 16;

/// Lỗi của PAL allocator — **một** kiểu cho cả hai tầng, không nuốt mã nguồn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllocError {
    /// `align` không phải luỹ thừa 2 / `size` vượt một trang — `PageArena` từ chối **trước** khi
    /// lấy trang (G9a).
    InvalidLayout,
    /// Hết trang trong nguồn ([`PageSource::alloc_pages`] trả `None`).
    OutOfMemory,
    /// `FrameArena` báo lỗi (cỡ Frame lạ, hết cửa sổ, chưa từng cấp…).
    Arena(FrameArenaError),
    /// Số trang cần vượt trần theo dõi hoặc cửa sổ VA không hợp lệ.
    NoSpace,
}

/// Số đo của [`Heap`] — lấy từ nguồn/arena tại thời điểm gọi, **không** phải hằng chép tay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeapStats {
    /// Byte đã cấp cho caller (kể cả đuôi trang bị bỏ khi sang trang mới).
    pub used: usize,
    /// Byte còn dùng được = phần còn của trang hiện tại + `trang_còn_lại * PAGE_SIZE`.
    pub capacity: usize,
    /// Số trang đã lấy khỏi nguồn.
    pub pages: usize,
    /// Trần số trang của nguồn.
    pub total_pages: usize,
    /// Số khối đã cấp thành công.
    pub blocks: usize,
    /// Số lần trả `OutOfMemory`.
    pub ooms: usize,
    /// Nhãn nguồn (`PageSource::source_tag`) — dữ liệu từ nguồn, không phải chuỗi viết trong chỗ in.
    pub source: &'static str,
}

/// Chia trang của một [`PageSource`] thành khối căn lề; đếm cấp/OOM.
///
/// Mọi lời gọi đều **an toàn** (không dereference): PAL trả **VA** của khối, caller nào cần ghi
/// thì đi qua lớp an toàn tương ứng (`vifast_user_abi::dma`/`mmio` của shim). Đây đúng ranh giới
/// `KT-424c`: allocator không mở đường đọc/ghi thô.
pub struct Heap<S: PageSource> {
    arena: PageArena,
    source: S,
    blocks: usize,
    ooms: usize,
}

impl<S: PageSource> Heap<S> {
    /// Arena mới trên `source`; `None` chỉ khi `PAGE_SIZE = 0` (không xảy ra — bất biến biên dịch).
    pub fn new(source: S) -> Option<Self> {
        PageArena::new(PAGE_SIZE).map(|arena| Self {
            arena,
            source,
            blocks: 0,
            ooms: 0,
        })
    }

    /// Cấp `size` byte căn `align`. Lỗi **nguyên tử**: `OutOfMemory` không đổi trạng thái arena.
    pub fn alloc(&mut self, size: usize, align: usize) -> Result<usize, AllocError> {
        match self.arena.alloc(size, align, &mut self.source) {
            Some(va) => {
                self.blocks += 1;
                Ok(va)
            }
            None => {
                // `PageArena` trả `None` cho cả layout sai và hết trang ⇒ phân biệt bằng cách kiểm
                // lại tham số (cùng điều kiện của `PageArena::alloc`), không đoán.
                if align == 0 || !align.is_power_of_two() || size > PAGE_SIZE || align > PAGE_SIZE {
                    Err(AllocError::InvalidLayout)
                } else {
                    self.ooms += 1;
                    Err(AllocError::OutOfMemory)
                }
            }
        }
    }

    /// Số đo hiện tại.
    pub fn stats(&self) -> HeapStats {
        let state = self.arena.state();
        HeapStats {
            used: state.used,
            capacity: self
                .arena
                .capacity(self.source.pages_total().saturating_sub(state.pages)),
            pages: state.pages,
            total_pages: self.source.pages_total(),
            blocks: self.blocks,
            ooms: self.ooms,
            source: self.source.source_tag(),
        }
    }

    /// Nguồn trang (đọc trạng thái/kế toán).
    pub const fn source(&self) -> &S {
        &self.source
    }
}

/// Cầu [`vifast_alloc::FrameArena`] → [`PageSource`] + **trả lại** trang.
///
/// `va_base` là VA của đáy cửa sổ trong VSpace của tiến trình (cửa sổ phải được map đủ để
/// `Heap` cấp ra VA dùng được; module này **không** tự map — mapping thuộc kernel/`Frame.Map`).
/// `const N` là số trang theo dõi được (bảng tĩnh, không `Vec`).
pub struct FrameArenaPages<const N: usize = MAX_TRACKED> {
    arena: FrameArena,
    va_base: usize,
    frames: [Option<ArenaFrame>; N],
}

impl<const N: usize> FrameArenaPages<N> {
    /// `va_base` phải khác 0 và căn [`PAGE_SIZE`]; `None` ⇔ cửa sổ không mô tả được.
    pub const fn new(arena: FrameArena, va_base: usize) -> Option<Self> {
        if va_base == 0 || !va_base.is_multiple_of(PAGE_SIZE) {
            return None;
        }
        if N == 0 {
            return None;
        }
        Some(Self {
            arena,
            va_base,
            frames: [None; N],
        })
    }

    /// Số trang đang sống (đo từ bảng theo dõi, không phải hằng).
    pub fn live_pages(&self) -> usize {
        let mut count = 0;
        let mut index = 0;
        while index < N {
            if self.frames[index].is_some() {
                count += 1;
            }
            index += 1;
        }
        count
    }

    /// Byte còn cấp được (đo từ `FrameArena`).
    pub fn free_bytes(&self) -> u32 {
        self.arena.free_bytes()
    }

    /// Sổ cái PA của `FrameArena` (đọc-only).
    pub const fn arena(&self) -> &FrameArena {
        &self.arena
    }

    /// Trả lại trang tại VA `va` (phải do [`PageSource::alloc_pages`] của chính nguồn này cấp).
    pub fn release(&mut self, va: usize) -> Result<(), AllocError> {
        let mut index = 0;
        while index < N {
            if let Some(frame) = self.frames[index] {
                let frame_va = self.va_base + frame.off as usize;
                if frame_va == va {
                    self.arena.free(frame).map_err(AllocError::Arena)?;
                    self.frames[index] = None;
                    return Ok(());
                }
            }
            index += 1;
        }
        // Chưa từng cấp (hoặc đã trả): fail-closed, không đụng sổ cái.
        Err(AllocError::NoSpace)
    }

    /// Bất biến kế toán của `FrameArena`: liệt kê Frame sống rồi để allocator chứng minh phủ kín.
    pub fn check_accounting(&self) -> Result<(), AllocError> {
        let mut live = [(0u32, 0u32); N];
        let mut count = 0;
        let mut index = 0;
        while index < N {
            if let Some(frame) = self.frames[index] {
                live[count] = (frame.off, 1u32 << frame.size_bits);
                count += 1;
            }
            index += 1;
        }
        self.arena
            .check_accounting(&live[..count])
            .map_err(AllocError::Arena)
    }
}

/// **`KT-428`** — số đo một vòng cấp/thu hồi Frame (ledger của `FrameArena`, **0 deref**):
/// dùng cho bằng chứng QEMU "cấp N frame rồi trả N frame, sổ cái không lệch".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LedgerReport {
    /// Số Frame đang sống **sau khi cấp** (đo từ bảng theo dõi).
    pub pages_live: usize,
    /// Số Frame đang sống **sau khi thu hồi** (phải `0`).
    pub pages_after: usize,
    /// Byte còn cấp được trước vòng (đo từ `FrameArena`).
    pub free_before: u32,
    /// Byte còn cấp được sau vòng (**phải bằng** `free_before`).
    pub free_after: u32,
    /// `check_accounting()` xanh **cả** sau cấp và sau thu hồi.
    pub accounting_ok: bool,
}

/// **`KT-428`** — cấp `pages` Frame từ một `FrameArena` mới rồi trả **đủ**, đo sổ cái hai đầu.
///
/// Không map, không ghi bộ nhớ (VA chỉ là số dẫn xuất) ⇒ chạy được cả trên QEMU lẫn host mà
/// không cần cửa sổ PA thật. `pages == 0` hoặc vượt [`MAX_TRACKED`] ⇒ `NoSpace` (fail-closed,
/// không cấp trang nào).
pub fn probe_frame_ledger(
    arena_base: u64,
    bytes: u32,
    va_base: usize,
    pages: usize,
) -> Result<LedgerReport, AllocError> {
    if pages == 0 || pages > MAX_TRACKED {
        return Err(AllocError::NoSpace);
    }
    let arena = FrameArena::new(arena_base, bytes);
    let mut source =
        FrameArenaPages::<MAX_TRACKED>::new(arena, va_base).ok_or(AllocError::NoSpace)?;
    let free_before = source.free_bytes();
    let mut allocated = [0usize; MAX_TRACKED];
    let mut index = 0;
    while index < pages {
        match source.alloc_pages(1) {
            Some(va) => {
                allocated[index] = va;
                index += 1;
            }
            None => return Err(AllocError::OutOfMemory),
        }
    }
    let pages_live = source.live_pages();
    source.check_accounting()?;
    let mut released = 0;
    while released < pages {
        source.release(allocated[released])?;
        released += 1;
    }
    let pages_after = source.live_pages();
    source.check_accounting()?;
    Ok(LedgerReport {
        pages_live,
        pages_after,
        free_before,
        free_after: source.free_bytes(),
        accounting_ok: true,
    })
}

impl<const N: usize> PageSource for FrameArenaPages<N> {
    fn alloc_pages(&mut self, n: usize) -> Option<usize> {
        // Chỉ một trang/lần: xem "Giới hạn có chủ ý" ở đầu tệp. `n != 1` ⇒ fail-closed, **không**
        // cấp trang nào (hợp đồng all-or-nothing của `PageSource`).
        if n != 1 {
            return None;
        }
        let frame = self.arena.alloc(12).ok()?;
        // Ghi vào bảng theo dõi; bảng đầy ⇒ trả Frame ngay (không rò rỉ sổ cái).
        let mut index = 0;
        while index < N {
            if self.frames[index].is_none() {
                self.frames[index] = Some(frame);
                return Some(self.va_base + frame.off as usize);
            }
            index += 1;
        }
        let _ = self.arena.free(frame);
        None
    }

    fn pages_total(&self) -> usize {
        self.arena.capacity() as usize / PAGE_SIZE
    }

    fn source_tag(&self) -> &'static str {
        "frame-arena"
    }

    fn frames_total(&self) -> usize {
        self.live_pages()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE_VA: usize = 0x8000_0000;
    const ARENA_BASE: u64 = 0x9000_0000;

    fn frame_pages(capacity_bytes: u32) -> FrameArenaPages<8> {
        let arena = FrameArena::new(ARENA_BASE, capacity_bytes);
        FrameArenaPages::<8>::new(arena, BASE_VA).expect("cua so VA hop le")
    }

    #[test]
    fn heap_cap_khoi_tren_hai_trang_va_do_duoc() {
        let mut heap = Heap::new(frame_pages(2 * PAGE_SIZE as u32)).expect("heap");
        let first = heap.alloc(1000, 8).expect("khoi 1");
        let second = heap.alloc(1000, 8).expect("khoi 2");
        let third = heap.alloc(32, 8).expect("khoi 3 cung trang 1");
        assert_eq!(third, second + 1000, "khối căn 8 nằm liền sau");
        assert!(first < second);
        let stats = heap.stats();
        assert_eq!(stats.blocks, 3);
        assert_eq!(stats.pages, 1, "ba khối vừa một trang 4 KiB");
        assert_eq!(stats.total_pages, 2);
        assert_eq!(stats.source, "frame-arena");
        assert!(stats.used >= 2032);
    }

    #[test]
    fn heap_oom_khi_het_trang_va_dem_dung() {
        let mut heap = Heap::new(frame_pages(PAGE_SIZE as u32)).expect("heap");
        heap.alloc(PAGE_SIZE, 8).expect("dung het mot trang");
        assert_eq!(heap.alloc(16, 8), Err(AllocError::OutOfMemory));
        assert_eq!(heap.alloc(16, 8), Err(AllocError::OutOfMemory));
        let stats = heap.stats();
        assert_eq!(stats.ooms, 2);
        assert_eq!(stats.pages, 1, "OOM không lấy thêm trang");
    }

    #[test]
    fn heap_layout_sai_khong_tieu_trang() {
        let mut heap = Heap::new(frame_pages(PAGE_SIZE as u32)).expect("heap");
        assert_eq!(heap.alloc(16, 3), Err(AllocError::InvalidLayout));
        assert_eq!(heap.alloc(PAGE_SIZE + 1, 8), Err(AllocError::InvalidLayout));
        let stats = heap.stats();
        assert_eq!(stats.pages, 0);
        assert_eq!(stats.ooms, 0);
        assert_eq!(stats.blocks, 0);
    }

    #[test]
    fn frame_arena_pages_cap_va_thu_hoi_giu_ke_toan() {
        let mut pages = frame_pages(4 * PAGE_SIZE as u32);
        let a = pages.alloc_pages(1).expect("trang a");
        let b = pages.alloc_pages(1).expect("trang b");
        assert_eq!(b, a + PAGE_SIZE);
        assert_eq!(pages.live_pages(), 2);
        assert_eq!(pages.frames_total(), 2);
        pages.check_accounting().expect("ke toan sau cap");
        pages.release(a).expect("tra trang a");
        assert_eq!(pages.live_pages(), 1);
        pages.check_accounting().expect("ke toan sau thu hoi");
        // Trang vừa trả cấp lại được (first-fit hole).
        let c = pages.alloc_pages(1).expect("cap lai");
        assert_eq!(c, a, "first-fit lấy lại đúng hole");
        assert_eq!(
            pages.release(a + 3 * PAGE_SIZE),
            Err(AllocError::NoSpace),
            "VA chưa từng cấp ⇒ fail-closed"
        );
    }

    #[test]
    fn frame_arena_pages_oom_nguyen_tu() {
        let mut pages = frame_pages(PAGE_SIZE as u32);
        pages.alloc_pages(1).expect("trang duy nhat");
        let before = pages.arena().used_bytes();
        assert_eq!(pages.alloc_pages(1), None);
        assert_eq!(pages.arena().used_bytes(), before, "OOM không đổi sổ cái");
        assert_eq!(pages.live_pages(), 1);
    }

    #[test]
    fn frame_arena_pages_khong_cap_dai_nhieu_trang() {
        let mut pages = frame_pages(4 * PAGE_SIZE as u32);
        assert_eq!(pages.alloc_pages(2), None);
        assert_eq!(pages.live_pages(), 0);
        assert_eq!(pages.arena().used_bytes(), 0, "all-or-nothing");
    }

    #[test]
    fn probe_ledger_cap_roi_tra_du_va_so_cai_khong_lech() {
        let report =
            probe_frame_ledger(ARENA_BASE, 4 * PAGE_SIZE as u32, BASE_VA, 3).expect("probe");
        assert_eq!(report.pages_live, 3, "cấp đúng 3 Frame");
        assert_eq!(report.pages_after, 0, "trả đủ ⇒ 0 Frame sống");
        assert_eq!(
            report.free_after, report.free_before,
            "thu hồi trả sổ cái về đúng ban đầu (không rò)"
        );
        assert!(report.accounting_ok);
        // Biên: 0 trang / vượt trần theo dõi ⇒ fail-closed, không cấp.
        assert_eq!(
            probe_frame_ledger(ARENA_BASE, PAGE_SIZE as u32, BASE_VA, 0),
            Err(AllocError::NoSpace)
        );
        assert_eq!(
            probe_frame_ledger(ARENA_BASE, PAGE_SIZE as u32, BASE_VA, MAX_TRACKED + 1),
            Err(AllocError::NoSpace)
        );
    }

    #[test]
    fn heap_tren_nguon_tinh_van_chay_va_khong_dereference() {
        let mut heap = Heap::new(StaticPages::new(BASE_VA, PAGE_SIZE, 2)).expect("heap static");
        heap.alloc(64, 64).expect("khoi 1");
        heap.alloc(64, 64).expect("khoi 2");
        assert_eq!(heap.stats().source, "static");
    }
}
