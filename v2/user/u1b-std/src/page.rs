// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424c`** — bản **PAL-local** (rút gọn) của `vifast_user_abi::page`, đủ cho [`crate::alloc`].
//!
//! # Vì sao phải chép thay vì re-export
//!
//! `v2/user/runtime/lib.rs` mở `pub mod page;` bằng `#[cfg(any(test, rt_alloc))]`; `rt_alloc` là
//! `--cfg` do `build.rs` của các `vifast-kbin-*` truyền cho **ảnh** U-mode — **không phải feature**.
//! Khi `vifast-urt` được build làm **dependency** của crate này trong workspace `v2/user` (host
//! test `cargo test -p vifast-u1b-std`, không đặt `RUSTFLAGS`), cfg ấy vắng ⇒ module không tồn
//! tại ⇒ `E0432: unresolved import vifast_user_abi::page`.
//!
//! Thêm feature cho `vifast-urt` đã **đo và revert**: feature hợp nhất toàn workspace ⇒
//! `vifast-virtio-u` (`compile_error!` khi thiếu `--cfg rt_alloc`) nổ và `programs/u1a.rs` mất
//! `vifast_rt::BumpAlloc`/`heap_stats`.
//!
//! Vì vậy crate giữ **bản sao tối thiểu, thuần an toàn (0 `unsafe`)**: [`PageSource`],
//! [`StaticPages`], [`PageArena`] + [`PAGE_SIZE`]. Nguồn: `v2/user/runtime/page.rs` (`KT-420`) —
//! chép **nguyên logic** `new`/`alloc`/`fit`/`capacity`/`state`/`alloc_pages`; bỏ `Frame`,
//! `FramePages`, `restore` (PAL không dùng — bản đầy đủ vẫn là nguồn sự thật cho ảnh U-mode).
//! Trùng lặp có chủ ý: nếu `runtime/page.rs` đổi ngữ nghĩa các hàm được chép thì phải sửa cả hai
//! (xem `README.md`, mục "Bản sao `page` trong crate").

/// Cỡ một trang — 4 KiB, cùng giá trị với `vifast_user_abi::page::PAGE_SIZE` (Sv39/4-level 4 KiB;
/// có ca `hang_so_trang_khop_shim` khi biên dịch với `--cfg rt_alloc`).
pub const PAGE_SIZE: usize = 4096;

/// Nguồn cấp **trang** cho allocator — hợp đồng giữ nguyên như `vifast_user_abi::page::PageSource`:
///
/// * `alloc_pages(n)` trả VA của `n` trang **liền nhau**, **chưa từng cấp** (không aliasing),
///   hoặc `None` khi không đủ; **tất cả hoặc không** (`None` ⇒ không trang nào bị đánh dấu).
/// * `n == 0` ⇒ `None`; nguồn **không** được trả VA `0` (giá trị dành riêng "chưa có trang").
/// * `pages_total()` là **trần** số trang (cho `capacity`/`heap_stats`).
pub trait PageSource {
    /// Cấp `n` trang **liền nhau** (VA trang đầu), hoặc `None`.
    fn alloc_pages(&mut self, n: usize) -> Option<usize>;

    /// Cấp một trang; mặc định = `alloc_pages(1)`.
    fn alloc_page(&mut self) -> Option<usize> {
        self.alloc_pages(1)
    }

    /// Trần số trang nguồn có thể cấp.
    fn pages_total(&self) -> usize;

    /// Nhãn nguồn cho dòng evidence (`src=…`) — **dữ liệu**, không phải chuỗi viết trong chỗ in.
    fn source_tag(&self) -> &'static str {
        ""
    }

    /// Số **khung** nguồn đang giữ (mặc định `0` — nguồn không phải khung).
    fn frames_total(&self) -> usize {
        0
    }
}

/// Nguồn trang trên **arena tĩnh** — số học thuần `base + i * page_size` (không dereference).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaticPages {
    base: usize,
    page_size: usize,
    max_pages: usize,
    issued: usize,
}

impl StaticPages {
    /// Nguồn mới trên `max_pages` trang bắt đầu từ `base`.
    pub const fn new(base: usize, page_size: usize, max_pages: usize) -> Self {
        Self {
            base,
            page_size,
            max_pages,
            issued: 0,
        }
    }

    /// Số trang đã cấp.
    pub const fn issued(&self) -> usize {
        self.issued
    }

    /// Cỡ trang của nguồn.
    pub const fn page_size(&self) -> usize {
        self.page_size
    }
}

impl PageSource for StaticPages {
    fn alloc_pages(&mut self, n: usize) -> Option<usize> {
        if n == 0 {
            return None;
        }
        let pages = self.issued.checked_add(n)?;
        if pages > self.max_pages {
            return None;
        }
        let offset = self.issued.checked_mul(self.page_size)?;
        let va = self.base.checked_add(offset)?;
        if va == 0 {
            return None;
        }
        // Cả dải `n` trang phải nằm trong `usize` (lời gọi trả một dải liền).
        va.checked_add(n.checked_mul(self.page_size)?)?;
        self.issued = pages;
        Some(va)
    }

    fn pages_total(&self) -> usize {
        self.max_pages
    }

    fn source_tag(&self) -> &'static str {
        "static"
    }
}

/// Trạng thái **tuần tự hoá được** của [`PageArena`] (bản đầy đủ giữ nó trong `AtomicUsize`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaState {
    /// VA trang hiện tại; `0` = chưa cấp trang nào.
    pub page: usize,
    /// Byte đã dùng trong trang hiện tại.
    pub cursor: usize,
    /// Số trang đã lấy từ nguồn.
    pub pages: usize,
    /// Tổng byte **không còn dùng được** (đã cấp + phần đuôi bỏ lại khi sang trang).
    pub used: usize,
}

impl ArenaState {
    /// Trạng thái rỗng (chưa cấp gì).
    pub const EMPTY: Self = Self {
        page: 0,
        cursor: 0,
        pages: 0,
        used: 0,
    };
}

/// Arena trang: chia mỗi trang thành khối **căn `align` tuyệt đối**, không cấp chồng lấn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageArena {
    page_size: usize,
    state: ArenaState,
}

impl PageArena {
    /// Arena rỗng trên trang cỡ `page_size`; `None` ⇔ `page_size = 0` (fail-closed, như nguồn).
    pub const fn new(page_size: usize) -> Option<Self> {
        if page_size == 0 {
            return None;
        }
        Some(Self {
            page_size,
            state: ArenaState::EMPTY,
        })
    }

    /// Trạng thái hiện tại (để caller lưu/đọc lại nếu bọc thành `GlobalAlloc`).
    pub const fn state(&self) -> ArenaState {
        self.state
    }

    /// Cỡ trang.
    pub const fn page_size(&self) -> usize {
        self.page_size
    }

    /// Tổng byte **còn dùng được** nếu nguồn còn `pages_left` trang nữa.
    pub fn capacity(&self, pages_left: usize) -> usize {
        let current = if self.state.page == 0 {
            0
        } else {
            self.page_size - self.state.cursor
        };
        current.saturating_add(pages_left.saturating_mul(self.page_size))
    }

    /// Cấp `size` byte căn `align` (luỹ thừa 2), lấy trang mới từ `source` khi cần.
    ///
    /// Trả **VA tuyệt đối** của khối, hoặc `None` khi: `align` không phải luỹ thừa 2/bằng 0;
    /// `size` hoặc `align` lớn hơn **một trang**; nguồn cạn trang. Khi `None`, trạng thái
    /// **không đổi** (không tiêu trang, không tiêu byte) — caller fail-closed.
    pub fn alloc<S: PageSource>(
        &mut self,
        size: usize,
        align: usize,
        source: &mut S,
    ) -> Option<usize> {
        if align == 0 || !align.is_power_of_two() || size > self.page_size || align > self.page_size
        {
            return None;
        }
        if self.state.page != 0 {
            if let Some(va) = self.fit(size, align) {
                return Some(va);
            }
        }
        // Trang mới: phần đuôi trang cũ **không** dùng lại được (bump) ⇒ tính vào `used`.
        let next = source.alloc_page()?;
        if self.state.page != 0 {
            self.state.used = self
                .state
                .used
                .saturating_add(self.page_size - self.state.cursor);
        }
        self.state.page = next;
        self.state.cursor = 0;
        self.state.pages += 1;
        self.fit(size, align)
    }

    /// Thử cấp trong **trang hiện tại** (không lấy trang mới). `None` ⇒ không vừa.
    fn fit(&mut self, size: usize, align: usize) -> Option<usize> {
        let base = self.state.page.checked_add(self.state.cursor)?;
        // `align` là luỹ thừa 2 ⇒ pad để `base + pad` chia hết `align`.
        let pad = match align.checked_sub(base % align) {
            Some(pad) if pad != align => pad,
            _ => 0,
        };
        let end = pad.checked_add(size)?;
        let left = self.page_size - self.state.cursor;
        if end > left {
            return None;
        }
        self.state.cursor += end;
        self.state.used += end;
        base.checked_add(pad)
    }
}

#[cfg(test)]
mod tests {
    use super::{PageArena, PageSource, StaticPages, PAGE_SIZE};

    /// Ca đối chiếu hằng số: chỉ biên dịch khi bật đúng `--cfg rt_alloc` của ảnh (khi đó module
    /// gốc của shim tồn tại) ⇒ bắt lệch `PAGE_SIZE` giữa bản sao và nguồn sự thật.
    #[cfg(rt_alloc)]
    #[test]
    fn hang_so_trang_khop_shim() {
        assert_eq!(PAGE_SIZE, vifast_user_abi::page::PAGE_SIZE);
    }

    /// **Đối chiếu từng bước** với module gốc của shim (chỉ biên dịch khi có `--cfg rt_alloc`,
    /// đúng lúc `vifast_user_abi::page` tồn tại): cùng dãy `(size, align)` phải cho cùng VA,
    /// cùng `(page, cursor, pages, used)`, cùng `capacity` và cùng số trang đã lấy từ nguồn.
    #[cfg(rt_alloc)]
    #[test]
    fn hanh_vi_khop_shim_tung_buoc() {
        use shim::PageSource as _;
        use vifast_user_abi::page as shim;

        let mut ours = PageArena::new(PAGE_SIZE).expect("arena PAL");
        let mut theirs = shim::PageArena::new(shim::PAGE_SIZE).expect("arena shim");
        let mut our_src = StaticPages::new(0x8000_0000, PAGE_SIZE, 3);
        let mut shim_src = shim::StaticPages::new(0x8000_0000, shim::PAGE_SIZE, 3);
        // Dãy có: cấp liền trang, sang trang mới, căn tuyệt đối 4096, OOM, layout sai.
        let cases = [
            (1000usize, 8usize),
            (1000, 8),
            (32, 8),
            (4000, 1),
            (16, PAGE_SIZE),
            (4096, 1),
        ];
        for (size, align) in cases {
            let ours_va = ours.alloc(size, align, &mut our_src);
            let shim_va = theirs.alloc(size, align, &mut shim_src);
            assert_eq!(ours_va, shim_va, "VA khác: size={size} align={align}");
            let a = ours.state();
            let b = theirs.state();
            assert_eq!(
                (a.page, a.cursor, a.pages, a.used),
                (b.page, b.cursor, b.pages, b.used),
                "trạng thái arena khác: size={size} align={align}"
            );
            assert_eq!(our_src.issued(), shim_src.issued());
            assert_eq!(
                ours.capacity(our_src.pages_total() - a.pages),
                theirs.capacity(shim_src.pages_total() - b.pages)
            );
        }
    }

    #[test]
    fn trang_dau_can_le_tuyet_doi() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = StaticPages::new(0x1008, PAGE_SIZE, 2);
        assert_eq!(arena.alloc(16, 16, &mut src), Some(0x1010));
        let state = arena.state();
        assert_eq!(state.pages, 1);
        assert_eq!(state.cursor, 16 + 8);
        assert_eq!(state.used, 16 + 8);
        assert_eq!(arena.alloc(8, 16, &mut src), Some(0x1020));
        assert_eq!(arena.state().cursor, 16 + 8 + 8);
    }

    #[test]
    fn het_trang_tra_none_va_khong_doi_trang_thai() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = StaticPages::new(0x1000, PAGE_SIZE, 1);
        assert_eq!(arena.alloc(PAGE_SIZE, 1, &mut src), Some(0x1000));
        assert_eq!(src.issued(), 1);
        let before = arena.state();
        assert_eq!(arena.alloc(1, 1, &mut src), None);
        assert_eq!(arena.state(), before);
        assert_eq!(src.issued(), 1);
    }

    #[test]
    fn layout_sai_khong_tieu_trang() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = StaticPages::new(0x1000, PAGE_SIZE, 2);
        assert_eq!(arena.alloc(PAGE_SIZE + 1, 1, &mut src), None);
        assert_eq!(arena.alloc(16, 0, &mut src), None);
        assert_eq!(arena.alloc(16, 3, &mut src), None);
        assert_eq!(src.issued(), 0, "không được tiêu trang cho lời gọi sai");
        assert_eq!(arena.state().pages, 0);
    }

    #[test]
    fn nguon_tinh_all_or_nothing_va_chan_va_0() {
        let mut src = StaticPages::new(0x4000, PAGE_SIZE, 1);
        assert_eq!(src.alloc_pages(0), None, "n == 0 không cấp gì");
        assert_eq!(src.alloc_pages(2), None, "vượt trần ⇒ không cấp trang nào");
        assert_eq!(src.issued(), 0, "all-or-nothing");
        assert_eq!(src.alloc_pages(1), Some(0x4000));
        assert_eq!(src.source_tag(), "static");
        assert_eq!(src.pages_total(), 1);
    }
}
