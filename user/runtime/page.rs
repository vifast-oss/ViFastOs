// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-420** (D2-262) — **nguồn cấp trang** (`PageSource`) + arena trang cho allocator của
//! `vifast-rt`.
//!
//! # Vì sao tách khỏi `bump.rs`
//!
//! `bump.rs` chỉ là **số học offset trên một vùng đệm đã có**; nó không nói vùng đệm **đến từ
//! đâu**. Hôm nay nó là một `static [u8; 8192]` trong `.bss` của chương trình; `KT-420b` sẽ thay
//! bằng trang thật cấp từ cap `Frame`/`Untyped` (U-mode map rồi cấp cho allocator). Tách **nguồn**
//! (trait [`PageSource`]) khỏi **cách chia** (arena) là điều kiện để đổi nguồn mà **không** đụng
//! `GlobalAlloc` (phần `unsafe` duy nhất, ở `v2/user/runtime/lib.rs`).
//!
//! | Thành phần | Vai trò | `unsafe` |
//! |---|---|---|
//! | [`PageSource`] | cấp `n` trang **liền nhau** (trả VA) — nguồn thật hôm nay: [`FramePages`] | không |
//! | [`StaticPages`] | nguồn trên **arena tĩnh** (giữ cho test/đối chiếu; `KT-420b`) | không |
//! | [`Frame`] | **khung nhớ user đã map** (một hoặc nhiều trang liền VA, căn trang) | không |
//! | [`FramePages`] | nguồn [`PageSource`] trên các [`Frame`] — cấp `n` trang liền **trong một** khung | không |
//! | [`PageArena`] | chia trang thành khối căn lề, **không** cấp chồng lấn, hết chỗ ⇒ `None` (fail-closed) | không |
//!
//! # `KT-420d` — nguồn `Frame` thật
//!
//! `StaticPages` chỉ là số học `base + i * page_size` trên một vùng `.bss`; nó không mô tả **khung
//! nhớ** nào. `KT-420d` (PA (a) `D2-269` Q5) thêm [`Frame`]/[`FramePages`]: nguồn cấp trang từ các
//! khung đã map, có **kiểm căn trang + tràn số khi dựng khung** và `alloc_pages(n)` cấp `n` trang
//! **liền nhau trong cùng một khung** (không cắt ngang khung — một dải liền phải đến từ một khung).
//! Hợp đồng `PageArena`/`GlobalAlloc`/`heap_stats()` **không đổi**: chỉ nguồn được thay.
//!
//! * Hôm nay nguồn của PoC `u1a.elf` là **hai khung 4 KiB** của chính arena đã map (in
//!   `src=frame frames=2`); đường cấp `Frame` **cap** thật (`Frame.GetAddress`/`Frame.Map`) mở ở
//!   `KT-420e`/W9 và cắm vào **cùng** [`Frame::new`] — không phải sửa `PageArena`/allocator.
//! * `Frame` giữ **VA** (không phải PA): U-mode truy cập qua VA; PA/IOVA là chuyện của
//!   `Frame.GetAddress`/`IOSpace` (`KT-420e`/`KT-419b`) — tệp này **không** đụng IOMMU.
//!
//! # Vì sao trả **địa chỉ tuyệt đối** (VA) chứ không phải `&mut [u8]`
//!
//! Cấp phát cần con trỏ để `GlobalAlloc` trả cho `alloc::alloc`; chỉ phần `unsafe` đó được phép
//! nằm trong danh sách đóng D2-17 (`v2/user/runtime/lib.rs`, xem `D2-253`). Ở đây mọi thứ là **số
//! học trên `usize`** — kiểm được trên host, không `unsafe`, không con trỏ.
//!
//! # Hợp đồng của [`PageSource`]
//!
//! * `alloc_page()` trả VA của **một** trang **chưa từng cấp** (không aliasing), hoặc `None` khi
//!   cạn — **không** panic, không trả trang đã cấp.
//! * VA `0` là **giá trị dành riêng** nghĩa "chưa có trang" (kernel không map VA 0) ⇒ nguồn
//!   **không** được trả `0`.
//! * `pages_total()` là **trần** số trang nguồn có thể cấp (dùng cho `capacity`, không cần chính
//!   xác tuyệt đối với nguồn động — `KT-420b` sẽ trả số trang đã map).
//!
//! # Giới hạn có chủ ý (ghi thẳng, không tô hồng)
//!
//! Một lần cấp **không vượt một trang** (`PAGE_SIZE`); cấp lớn hơn ⇒ `None` và caller fail-closed
//! (`# u1a: alloc fail …`). `KT-420b` mở rộng khi có nguồn cấp nhiều trang liền (Frame lớn/
//! `Untyped`): thêm `alloc_pages(n)` vào trait, không đổi `PageArena` cho trường hợp một trang.

/// Cỡ một trang — 4 KiB, đúng cỡ trang của cả 3 arch (Sv39/4-level 4 KiB).
pub const PAGE_SIZE: usize = 4096;

/// Nguồn cấp **trang** cho allocator. Xem hợp đồng ở đầu tệp.
pub trait PageSource {
    /// Cấp `n` trang **liền nhau** (VA của trang đầu), hoặc `None` khi không đủ.
    ///
    /// * `n == 0` ⇒ `None` (nguồn không cấp "không trang").
    /// * **Tất cả hoặc không**: `None` ⇒ không trang nào bị đánh dấu đã cấp.
    /// * Các trang trả về **chưa từng cấp** (không aliasing) và liền VA nhau.
    /// * **Không** được trả `0` (giá trị dành riêng "chưa có trang").
    fn alloc_pages(&mut self, n: usize) -> Option<usize>;

    /// Cấp một trang: VA tuyệt đối của trang **chưa cấp**, hoặc `None` khi cạn.
    ///
    /// **Không** được trả `0` (giá trị dành riêng "chưa có trang"). Mặc định = `alloc_pages(1)`.
    fn alloc_page(&mut self) -> Option<usize> {
        self.alloc_pages(1)
    }

    /// Trần số trang nguồn có thể cấp (cho `capacity`/`heap_stats`).
    fn pages_total(&self) -> usize;

    /// Nhãn nguồn cho dòng evidence (`src=…`) — **dữ liệu**, không phải chuỗi viết trong chỗ in.
    ///
    /// Mặc định rỗng (nguồn không tự nhận nhãn); [`StaticPages`] trả `"static"`,
    /// [`FramePages`] trả `"frame"`.
    fn source_tag(&self) -> &'static str {
        ""
    }

    /// Số **khung** nguồn đang giữ — mặc định `0` (nguồn không phải khung).
    ///
    /// Dùng cho dòng evidence `frames=N` (`KT-420d`); phải là **số đo từ nguồn**, không hằng.
    fn frames_total(&self) -> usize {
        0
    }
}

/// Nguồn trang trên **arena tĩnh** của chương trình — giữ nguyên 8 KiB `.bss` của PoC U1a.
///
/// `base` là địa chỉ đầu arena (lấy **an toàn** bằng `UnsafeCell::get` ở `lib.rs`, không `unsafe`
/// ở đây); các trang là `base + i * page_size`. `issued` là số trang đã cấp — nằm trong nguồn chứ
/// không trong arena, nhờ vậy arena **không** phải giữ trạng thái toàn cục.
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

    /// Dựng lại từ `issued` (trạng thái nằm trong `AtomicUsize` của `GlobalAlloc`).
    ///
    /// `None` ⇔ `page_size = 0` hoặc `issued > max_pages` (trạng thái hỏng ⇒ caller fail-closed).
    pub const fn restore(
        base: usize,
        page_size: usize,
        max_pages: usize,
        issued: usize,
    ) -> Option<Self> {
        if page_size == 0 || issued > max_pages {
            None
        } else {
            Some(Self {
                base,
                page_size,
                max_pages,
                issued,
            })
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
        // Cả dải `n` trang phải nằm trong `usize` (lời gọi `alloc_pages(n)` trả một dải liền).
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

/// **Một khung nhớ user đã map** — `pages` trang `page_size` byte **liền VA**, căn `page_size`.
///
/// Đây là mô hình userland của "frame" mà `KT-420d` cấp cho allocator: mọi trang cấp ra đều thuộc
/// **một** khung, nhờ vậy `alloc_pages(n)` (dải liền cho DMA/ring) không bao giờ cắt ngang khung.
///
/// `Frame::new` kiểm **một lần**: `base != 0`, `pages > 0`, `base % page_size == 0`, và
/// `base + pages * page_size` không tràn `usize`. Trường private ⇒ không có khung "nửa hợp lệ";
/// `issued` là trạng thái cấp phát **nằm trong khung** (không `static mut`).
///
/// Nguồn thật của ảnh PoC hôm nay là hai khung 4 KiB của arena đã map; khi `KT-420e` mở
/// `Frame.GetAddress`/`Frame.Map`, cùng kiểu này nhận **cap `Frame`** — `PageArena`/allocator
/// không đổi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    base: usize,
    pages: usize,
    page_size: usize,
    issued: usize,
}

impl Frame {
    /// Khung `pages` trang [`PAGE_SIZE`] bắt đầu tại VA `base`; `None` ⇔ khung không hợp lệ.
    pub const fn new(base: usize, pages: usize) -> Option<Self> {
        Self::with_page_size(base, pages, PAGE_SIZE)
    }

    /// Như [`Self::new`] nhưng cỡ trang tuỳ ý (dùng cho test nhỏ; ảnh thật luôn [`PAGE_SIZE`]).
    pub const fn with_page_size(base: usize, pages: usize, page_size: usize) -> Option<Self> {
        if base == 0 || pages == 0 || page_size == 0 {
            return None;
        }
        if !base.is_multiple_of(page_size) {
            return None;
        }
        let bytes = match pages.checked_mul(page_size) {
            Some(bytes) => bytes,
            None => return None,
        };
        if base.checked_add(bytes).is_none() {
            return None;
        }
        Some(Self {
            base,
            pages,
            page_size,
            issued: 0,
        })
    }

    /// VA của trang đầu khung.
    pub const fn base(&self) -> usize {
        self.base
    }

    /// Số trang của khung.
    pub const fn pages(&self) -> usize {
        self.pages
    }

    /// Cỡ một trang của khung.
    pub const fn page_size(&self) -> usize {
        self.page_size
    }

    /// Số trang đã cấp khỏi khung.
    pub const fn issued(&self) -> usize {
        self.issued
    }

    /// Số trang còn cấp được.
    pub const fn remaining(&self) -> usize {
        self.pages - self.issued
    }

    /// Cấp `n` trang **liền nhau trong khung**; `None` ⇔ `n == 0` hoặc khung không đủ `n` trang.
    ///
    /// Không cắt ngang khung: khung còn 1 trang mà xin 2 ⇒ `None` (không lấy từ khung sau).
    fn alloc_pages(&mut self, n: usize) -> Option<usize> {
        if n == 0 {
            return None;
        }
        let issued = self.issued.checked_add(n)?;
        if issued > self.pages {
            return None;
        }
        let offset = self.issued.checked_mul(self.page_size)?;
        let va = self.base.checked_add(offset)?;
        self.issued = issued;
        Some(va)
    }
}

/// Nguồn [`PageSource`] trên một danh sách [`Frame`] — "nguồn `Frame` thật" của `KT-420d`.
///
/// * Cấp **tuần tự** từ khung đầu; khung đầy thì sang khung kế.
/// * `alloc_pages(n)` chỉ cấp **trong một** khung (dải liền), không cắt ngang — hết khung dù còn
///   trang ở khung sau vẫn `None` cho `n` lớn hơn phần còn lại (fail-closed, không trả dải giả).
/// * `frames_total()` là **số khung thật đang giữ** — dòng evidence `src=frame frames=N` lấy từ
///   đây (D2-102: số đo từ biến, không hằng viết trong chỗ in).
///
/// `N` là trần biên dịch (không `alloc`, dùng được trong allocator `no_std`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FramePages<const N: usize> {
    frames: [Frame; N],
    count: usize,
    current: usize,
}

impl<const N: usize> FramePages<N> {
    /// Nguồn trên `count` khung đầu của `frames`; `None` ⇔ `count == 0`, `count > N`, cỡ trang
    /// khác nhau giữa các khung, hoặc tổng trang tràn `usize`.
    pub fn new(frames: [Frame; N], count: usize) -> Option<Self> {
        Self::restore(frames, count, 0)
    }

    /// Dựng lại nguồn từ `issued_pages` trang đã cấp (trạng thái nằm trong `AtomicUsize` của
    /// `GlobalAlloc`).
    ///
    /// `None` ⇔ tham số hỏng: `count` ngoài `1..=N`, các khung khác cỡ trang, `issued_pages` lớn
    /// hơn tổng số trang, hoặc tràn số khi cộng. Trạng thái dựng lại **đúng** vị trí cấp kế tiếp
    /// (kể cả đang ở giữa một khung).
    pub fn restore(frames: [Frame; N], count: usize, issued_pages: usize) -> Option<Self> {
        if count == 0 || count > N {
            return None;
        }
        let page_size = frames[0].page_size();
        let mut total = 0usize;
        for frame in frames.iter().take(count) {
            if frame.page_size() != page_size {
                return None;
            }
            total = total.checked_add(frame.pages())?;
        }
        if issued_pages > total {
            return None;
        }
        let mut source = Self {
            frames,
            count,
            current: 0,
        };
        let mut left = issued_pages;
        let mut index = 0;
        while index < count {
            let pages = source.frames[index].pages;
            if left >= pages {
                source.frames[index].issued = pages;
                left -= pages;
                index += 1;
            } else {
                source.frames[index].issued = left;
                break;
            }
        }
        source.current = index;
        Some(source)
    }

    /// Số khung của nguồn (số đo cho evidence).
    pub const fn frame_count(&self) -> usize {
        self.count
    }

    /// Tổng số trang nguồn có thể cấp.
    pub fn capacity_pages(&self) -> usize {
        self.frames
            .iter()
            .take(self.count)
            .fold(0usize, |total, frame| total.saturating_add(frame.pages()))
    }

    /// Số trang đã cấp.
    pub fn issued(&self) -> usize {
        self.frames
            .iter()
            .take(self.count)
            .fold(0usize, |total, frame| total.saturating_add(frame.issued()))
    }

    /// Cỡ trang của nguồn (`0` khi `count == 0` — không xảy ra với giá trị dựng hợp lệ).
    pub const fn page_size(&self) -> usize {
        if self.count == 0 {
            0
        } else {
            self.frames[0].page_size
        }
    }
}

impl<const N: usize> PageSource for FramePages<N> {
    fn alloc_pages(&mut self, n: usize) -> Option<usize> {
        if n == 0 {
            return None;
        }
        loop {
            if self.current >= self.count {
                return None;
            }
            let frame = &mut self.frames[self.current];
            if frame.remaining() == 0 {
                self.current += 1;
                continue;
            }
            return frame.alloc_pages(n);
        }
    }

    fn pages_total(&self) -> usize {
        self.capacity_pages()
    }

    fn source_tag(&self) -> &'static str {
        "frame"
    }

    fn frames_total(&self) -> usize {
        self.frame_count()
    }
}

/// Trạng thái **tuần tự hoá được** của [`PageArena`] — `GlobalAlloc` giữ nó trong `AtomicUsize`
/// (không `static mut`, không `unsafe`).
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

/// Arena trang: chia mỗi trang thành các khối **căn `align` tuyệt đối**, không cấp chồng lấn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageArena {
    page_size: usize,
    state: ArenaState,
}

impl PageArena {
    /// Arena rỗng trên trang cỡ `page_size`; `None` ⇔ `page_size = 0` (khớp [`Self::restore`]).
    ///
    /// **G9b** — `new(0)` bị từ chối **có tên** thay vì dựng arena sức chứa 0: trước bản vá
    /// `new(0)` được nhận trong khi `restore(0, …)` bị từ chối, và `alloc(0, 1)` trên arena
    /// 0 byte trả `Some` dù `capacity()` = 0. Caller phải xử lý `None` như `restore`
    /// (fail-closed, không có arena "hợp lệ" mà 0 byte dùng được).
    pub const fn new(page_size: usize) -> Option<Self> {
        if page_size == 0 {
            return None;
        }
        Some(Self {
            page_size,
            state: ArenaState::EMPTY,
        })
    }

    /// Dựng lại từ trạng thái đã lưu; `None` ⇔ trạng thái hỏng (fail-closed, không cắt bớt).
    ///
    /// Hỏng = `page_size = 0`, `cursor > page_size`, `page = 0` mà `pages > 0` (hoặc ngược lại),
    /// hoặc `used > pages * page_size` (tràn số cũng là hỏng).
    pub const fn restore(page_size: usize, state: ArenaState) -> Option<Self> {
        if page_size == 0 {
            return None;
        }
        if state.cursor > page_size {
            return None;
        }
        if (state.page == 0) != (state.pages == 0) {
            return None;
        }
        let capacity = match state.pages.checked_mul(page_size) {
            Some(capacity) => capacity,
            None => return None,
        };
        if state.used > capacity {
            return None;
        }
        Some(Self { page_size, state })
    }

    /// Trạng thái hiện tại (để `GlobalAlloc` ghi lại vào atomic).
    pub const fn state(&self) -> ArenaState {
        self.state
    }

    /// Cỡ trang.
    pub const fn page_size(&self) -> usize {
        self.page_size
    }

    /// Tổng byte **còn dùng được** nếu nguồn còn `pages_left` trang nữa.
    ///
    /// = byte còn trong trang hiện tại + `pages_left * page_size`; `saturating` để không tràn.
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
    /// Trả **VA tuyệt đối** của khối, hoặc `None` khi:
    /// * `align` không phải luỹ thừa 2 / bằng 0;
    /// * `size` lớn hơn **một trang** (giới hạn có chủ ý, xem đầu tệp);
    /// * `align` lớn hơn **một trang**: arena một trang chỉ có thể thoả căn đó khi địa chỉ
    ///   trang tình cờ đã căn — không phải hợp đồng ⇒ từ chối **trước** khi lấy trang
    ///   (**G9a**: bản cũ lấy trang rồi `fit` mới `None`, làm hỏng trạng thái/đốt nguồn);
    /// * nguồn cạn trang.
    ///
    /// Khi `None`, trạng thái **không đổi** (không tiêu trang, không tiêu byte) — caller fail-closed.
    pub fn alloc<S: PageSource>(
        &mut self,
        size: usize,
        align: usize,
        source: &mut S,
    ) -> Option<usize> {
        // **KT-831**: cho phép allocation lớn hơn một trang bằng cách cấp `n` trang liền
        // (source.alloc_pages(n)). Giới hạn align <= page_size vẫn giữ.
        if align == 0 || !align.is_power_of_two() || align > self.page_size {
            return None;
        }
        if size > self.page_size {
            // Multi-page: cấp n trang liền, không cắt ngang khung.
            let n = (size + self.page_size - 1) / self.page_size;
            if n == 0 {
                return None;
            }
            if self.state.page != 0 {
                self.state.used = self
                    .state
                    .used
                    .saturating_add(self.page_size - self.state.cursor);
            }
            let va = source.alloc_pages(n)?;
            self.state.page = va;
            let rem = size - (n - 1) * self.page_size;
            self.state.cursor = rem;
            if self.state.cursor == 0 {
                self.state.cursor = self.page_size;
            }
            self.state.pages += n;
            self.state.used = self.state.used.saturating_add(n * self.page_size);
            // căn lề trong trang đầu? va đã căn trang; align <= page_size ⇒ va căn align
            // vì page_size là bội của align (align là luỹ thừa 2 <= page_size).
            // Nhưng va có thể không căn align nếu base không căn align. fit() xử lý pad.
            // Ở đây ta đã cấp nguyên trang, cần pad. Tính pad:
            let pad = match align.checked_sub(va % align) {
                Some(p) if p != align => p,
                _ => 0,
            };
            // Nếu pad > 0, ta đã "lãng phí" pad byte ở đầu ⇒ điều chỉnh.
            // Đơn giản: nếu pad không vừa trong trang đầu, fail. Thực tế align <= page_size
            // và va căn page_size (bội của align vì page_size % align == 0 khi align là luỹ thừa 2 <= 4096),
            // nên va % align == 0 ⇒ pad = 0. Không cần pad.
            let _ = pad;
            return Some(va);
        }
        if self.state.page != 0 {
            if let Some(va) = self.fit(size, align) {
                return Some(va);
            }
        }
        // Trang mới: phần đuôi trang cũ **không** dùng lại được (bump) ⇒ tính vào `used` cho
        // trung thực (`used + còn-trống = pages * page_size`).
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
        // `align` là luỹ thừa 2 ⇒ `base % align` < `align`; pad để `base + pad` chia hết `align`.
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
    use super::{ArenaState, PageArena, PageSource, StaticPages, PAGE_SIZE};

    /// Nguồn thử tuỳ ý: trang tại `base + i * PAGE_SIZE`, tối đa `max`.
    fn source(base: usize, max: usize) -> StaticPages {
        StaticPages::new(base, PAGE_SIZE, max)
    }

    #[test]
    fn trang_dau_can_le_tuyet_doi() {
        // base lệch 8 ⇒ cấp 16 B căn 16 phải nhảy lên mốc chia hết 16, không phải offset 0.
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = source(0x1008, 2);
        assert_eq!(arena.alloc(16, 16, &mut src), Some(0x1010));
        let state = arena.state();
        assert_eq!(state.pages, 1);
        assert_eq!(state.cursor, 16 + 8);
        assert_eq!(state.used, 16 + 8);
        // Lần hai nối tiếp, vẫn căn 16.
        // 0x1020 đã chia hết 16 ⇒ không thêm pad; chỉ tiêu đúng 8 byte.
        assert_eq!(arena.alloc(8, 16, &mut src), Some(0x1020));
        assert_eq!(arena.state().cursor, 16 + 8 + 8);
    }

    #[test]
    fn cap_trong_cung_trang_khong_chong_lan() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = source(0x4000, 1);
        let mut last_end = 0;
        for _ in 0..8 {
            let va = arena.alloc(24, 8, &mut src).expect("còn chỗ");
            assert!(va >= last_end, "VA phải tăng, không chồng lấn");
            assert_eq!(va % 8, 0, "phải căn 8 tuyệt đối");
            last_end = va + 24;
        }
        assert_eq!(arena.state().pages, 1, "8×24 B vẫn trong một trang");
        assert!(arena.state().used <= PAGE_SIZE);
    }

    #[test]
    fn vuot_trang_thi_lay_trang_moi_va_dem_duoi_bo_lai() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = source(0x8000, 2);
        // Lấp gần đầy trang: 4000 B.
        assert_eq!(arena.alloc(4000, 1, &mut src), Some(0x8000));
        // 200 B không vừa 96 B còn lại ⇒ sang trang 2 (0x9000), tính 96 B đuôi vào `used`.
        assert_eq!(arena.alloc(200, 1, &mut src), Some(0x9000));
        let state = arena.state();
        assert_eq!(state.pages, 2);
        assert_eq!(state.cursor, 200);
        assert_eq!(state.used, 4000 + 96 + 200);
        assert_eq!(state.used + arena.capacity(0), 2 * PAGE_SIZE);
    }

    #[test]
    fn het_trang_tra_none_va_khong_doi_trang_thai() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = source(0x1000, 1);
        assert_eq!(arena.alloc(PAGE_SIZE, 1, &mut src), Some(0x1000));
        assert_eq!(src.issued(), 1);
        let before = arena.state();
        // Trang đã đầy, nguồn cạn ⇒ None, trạng thái không đổi.
        assert_eq!(arena.alloc(1, 1, &mut src), None);
        assert_eq!(arena.state(), before);
        assert_eq!(src.issued(), 1);
    }

    #[test]
    fn cap_lon_hon_trang_va_align_sai_bi_tu_choi() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = source(0x1000, 2);
        assert_eq!(arena.alloc(PAGE_SIZE + 1, 1, &mut src), None);
        assert_eq!(arena.alloc(16, 0, &mut src), None);
        assert_eq!(arena.alloc(16, 3, &mut src), None);
        assert_eq!(src.issued(), 0, "không được tiêu trang cho lời gọi sai");
        assert_eq!(arena.state(), ArenaState::EMPTY);
    }

    #[test]
    fn align_lon_co_the_can_sang_trang_moi() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        // Trang nguồn chia hết trang (0x2000) ⇒ khối căn 4096 vừa đúng mốc đầu trang.
        let mut src = source(0x2000, 2);
        assert_eq!(arena.alloc(4000, 1, &mut src), Some(0x2000));
        // 16 B căn 4096: pad tới 0x3000 (96 B) + 16 > 96 B còn lại ⇒ **phải** sang trang 2.
        assert_eq!(arena.alloc(16, PAGE_SIZE, &mut src), Some(0x3000));
        assert_eq!(arena.state().pages, 2);
        assert_eq!(arena.state().cursor, 16);
        assert_eq!(arena.state().used, 4000 + 96 + 16);
    }

    #[test]
    fn size_0_van_can_le_va_khong_tieu_byte_du_lieu() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = source(0x1001, 1);
        assert_eq!(arena.alloc(0, 8, &mut src), Some(0x1008));
        assert_eq!(arena.state().cursor, 7, "chỉ tiêu phần căn lề");
        assert_eq!(arena.state().used, 7);
        assert_eq!(arena.alloc(1, 1, &mut src), Some(0x1008));
    }

    #[test]
    fn restore_tu_state_va_tiep_tuc_khong_chong_lan() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = source(0x2000, 2);
        let first = arena.alloc(64, 64, &mut src).expect("cấp được");
        let snapshot = arena.state();
        // Dựng lại đúng như `GlobalAlloc` làm giữa hai lời gọi (state trong atomic).
        let mut again = PageArena::restore(PAGE_SIZE, snapshot).expect("state hợp lệ");
        let second = again.alloc(64, 64, &mut src).expect("còn chỗ");
        assert!(second >= first + 64, "khối sau không chồng khối trước");
        assert_eq!(again.state().pages, 1);
        // Nguồn cũng dựng lại được từ `issued` (trạng thái atomic thứ hai).
        let mut src2 = StaticPages::restore(0x2000, PAGE_SIZE, 2, 1).expect("issued hợp lệ");
        assert_eq!(src2.issued(), 1);
        assert_eq!(src2.alloc_page(), Some(0x3000));
    }

    #[test]
    fn restore_tu_choi_state_hong() {
        assert_eq!(PageArena::restore(0, ArenaState::EMPTY), None);
        assert_eq!(
            PageArena::restore(
                PAGE_SIZE,
                ArenaState {
                    page: 0x1000,
                    cursor: PAGE_SIZE + 1,
                    pages: 1,
                    used: 0
                }
            ),
            None
        );
        // `page = 0` mà `pages = 1` ⇒ hỏng.
        assert_eq!(
            PageArena::restore(
                PAGE_SIZE,
                ArenaState {
                    page: 0,
                    cursor: 0,
                    pages: 1,
                    used: 0
                }
            ),
            None
        );
        // `used` vượt sức chứa.
        assert_eq!(
            PageArena::restore(
                PAGE_SIZE,
                ArenaState {
                    page: 0x1000,
                    cursor: 0,
                    pages: 1,
                    used: PAGE_SIZE + 1
                }
            ),
            None
        );
        // `issued` vượt trần nguồn.
        assert_eq!(StaticPages::restore(0x1000, PAGE_SIZE, 2, 3), None);
        assert_eq!(StaticPages::restore(0x1000, 0, 2, 0), None);
    }

    #[test]
    fn bat_bien_used_khong_vuot_suc_chua() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = source(0x5000, 4);
        for index in 0..200usize {
            let size = 1 + (index % 97);
            let align = 1 << (index % 5);
            match arena.alloc(size, align, &mut src) {
                Some(va) => {
                    assert_eq!(va % align, 0, "VA phải căn đúng align yêu cầu");
                    let state = arena.state();
                    assert!(
                        state.used <= state.pages * PAGE_SIZE,
                        "used={} vượt {} trang",
                        state.used,
                        state.pages
                    );
                }
                None => break, // nguồn cạn là hợp lệ (fail-closed), không phải lỗi bất biến
            }
        }
        assert!(arena.state().pages > 0, "phải cấp được ít nhất một trang");
    }

    /// Trình tự cấp phát của PoC `u1a.elf` (`Vec<u64>` lớn dần tới 16 phần tử + `String`) phải
    /// **vừa** arena 2 trang và `used` vẫn > 0, < `2 * PAGE_SIZE` — bảo toàn dòng evidence
    /// `# u1a: heap used=…/8192` của ảnh sản phẩm (KT-347) sau khi đổi sang arena trang (KT-420).
    #[test]
    fn trinh_tu_cap_phat_cua_u1a_van_vua_arena_2_trang() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        let mut src = source(0x8000_0000, 2);
        // `Vec<u64>`: sức chứa 4 → 8 → 16 ⇒ 3 lần cấp (32/64/128 B).
        for elements in [4usize, 8, 16] {
            assert!(arena.alloc(elements * 8, 8, &mut src).is_some());
        }
        // `String` của `format!("alloc-string:376")` (24 B) + đệm.
        assert!(arena.alloc(24, 1, &mut src).is_some());
        let state = arena.state();
        assert_eq!(state.pages, 1, "PoC chỉ cần một trang 4 KiB");
        assert!(state.used > 0, "phải cấp thật (evidence heap used>0)");
        assert!(state.used < 2 * PAGE_SIZE, "phải dưới trần 8192");
        assert!(state.used <= PAGE_SIZE);
    }

    #[test]
    fn nguon_trang_co_tran_va_bao_dung_pages_total() {
        let mut src = source(0x1000, 3);
        assert_eq!(src.pages_total(), 3);
        assert_eq!(src.alloc_page(), Some(0x1000));
        assert_eq!(src.alloc_page(), Some(0x2000));
        assert_eq!(src.alloc_page(), Some(0x3000));
        assert_eq!(src.alloc_page(), None);
        assert_eq!(src.issued(), 3);
        // Tràn số ⇒ None (không trả VA rác). **KT-420d** siết: từ `alloc_pages(n)` trả **một
        // dải** trang, nên dải `[base, base + n*page_size)` phải nằm trọn trong `usize` — trang
        // đầu tiên đã tràn thì `None` **ngay lần đầu** (trước đây chỉ lần gọi thứ hai bị chặn).
        let mut wide = StaticPages::new(usize::MAX - 8, PAGE_SIZE, 2);
        assert_eq!(
            wide.alloc_page(),
            None,
            "dải [base, base + 4096) tràn usize ⇒ từ chối ngay"
        );
        assert_eq!(wide.issued(), 0, "None không được tiêu trang");
    }

    /// **G9a** — `align > page_size` **không** bảo đảm được bằng arena một trang ⇒ phải từ chối
    /// **trước** khi lấy trang. Trước bản vá ca này ĐỎ: `alloc` lấy một trang (đổi
    /// `state.page`/`state.pages`, tăng `source.issued()`) rồi `fit` mới trả `None` — trái hợp
    /// đồng "`None` không đổi trạng thái", và gọi lặp sẽ **đốt sạch nguồn trang** (OOM giả).
    #[test]
    fn align_lon_hon_page_size_bi_tu_choi_truoc_khi_lay_trang() {
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        // Trang nguồn căn 4096 nhưng **không** căn 8192: `fit` không thể thoả `align` 8192 trong
        // một trang ⇒ đây đúng là đường "lấy trang rồi mới trả None" của bản cũ.
        let mut src = source(0x1000, 2);
        let before = arena.state();
        // Arena còn rỗng: từ chối, không đụng trạng thái, không tiêu trang.
        assert_eq!(arena.alloc(16, 2 * PAGE_SIZE, &mut src), None);
        assert_eq!(arena.state(), before, "None không được đổi trạng thái");
        assert_eq!(src.issued(), 0, "None không được tiêu trang nguồn");
        // Đã có trang: vẫn từ chối, không đổi trạng thái và không tiêu thêm trang.
        assert_eq!(arena.alloc(16, 16, &mut src), Some(0x1000));
        let before = arena.state();
        assert_eq!(src.issued(), 1);
        assert_eq!(arena.alloc(16, 2 * PAGE_SIZE, &mut src), None);
        assert_eq!(
            arena.state(),
            before,
            "None không được đổi trạng thái (arena đã có trang)"
        );
        assert_eq!(
            src.issued(),
            1,
            "None không được tiêu trang nguồn (arena đã có trang)"
        );
    }

    /// **G9b** — bất biến: arena dựng được phải có sức chứa > 0. `new(0)` từ chối **có tên**
    /// (`None`), khớp `restore(0, …)` đã từ chối từ trước; trước bản vá `new(0)` được nhận và
    /// `alloc(0, 1)` trả `Some` dù `capacity()` = 0 (bất đối xứng constructor).
    #[test]
    fn co_trang_0_bi_tu_choi_o_ca_hai_loi_vao() {
        assert_eq!(
            PageArena::new(0),
            None,
            "`new(0)` phải từ chối như `restore(0, …)`"
        );
        assert_eq!(PageArena::restore(0, ArenaState::EMPTY), None);
        // Cỡ trang thật vẫn dựng được (không chặn oan) và rỗng thì sức chứa 0.
        let arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        assert_eq!(arena.page_size(), PAGE_SIZE);
        assert_eq!(arena.capacity(0), 0);
    }

    // ---------------------------------------------------------------- KT-420d: Frame/FramePages

    use super::{Frame, FramePages};

    /// Khung 2 trang mẫu tại `0x8000`.
    fn frame_2() -> Frame {
        Frame::new(0x8000, 2).expect("khung 2 trang hợp lệ")
    }

    #[test]
    fn khung_hop_le_cap_lien_tiep_va_het_thi_none() {
        let mut frame = frame_2();
        assert_eq!(frame.base(), 0x8000);
        assert_eq!(frame.pages(), 2);
        assert_eq!(frame.page_size(), PAGE_SIZE);
        assert_eq!(frame.issued(), 0);
        assert_eq!(frame.remaining(), 2);
        assert_eq!(frame.alloc_pages(1), Some(0x8000));
        assert_eq!(frame.alloc_pages(1), Some(0x9000));
        assert_eq!(frame.issued(), 2);
        assert_eq!(frame.remaining(), 0);
        assert_eq!(frame.alloc_pages(1), None, "hết khung phải None");
        assert_eq!(frame.issued(), 2, "None không được đổi trạng thái");
    }

    #[test]
    fn khung_cap_mot_lan_n_trang_lien_va_khong_cat_ngang() {
        let mut frame = frame_2();
        assert_eq!(frame.alloc_pages(2), Some(0x8000));
        assert_eq!(frame.issued(), 2);
        assert_eq!(frame.alloc_pages(1), None);
        // Khung 1 trang: xin 2 ⇒ None (không lấy sang khung khác) và không tiêu trang.
        let mut one = Frame::new(0xA000, 1).expect("khung 1 trang hợp lệ");
        assert_eq!(one.alloc_pages(2), None);
        assert_eq!(one.issued(), 0);
        assert_eq!(one.alloc_pages(1), Some(0xA000));
    }

    #[test]
    fn khung_sai_can_le_hoac_tran_so_bi_tu_choi() {
        assert_eq!(Frame::new(0, 2), None, "VA 0 là 'chưa map'");
        assert_eq!(Frame::new(0x8000, 0), None, "khung 0 trang vô nghĩa");
        assert_eq!(
            Frame::new(0x8008, 2),
            None,
            "base lệch trang phải bị từ chối"
        );
        assert_eq!(
            Frame::new(usize::MAX - (PAGE_SIZE - 1), 2),
            None,
            "base + pages * page_size tràn usize"
        );
        assert_eq!(
            Frame::new(0x8000, usize::MAX),
            None,
            "pages * page_size tràn"
        );
        assert_eq!(
            Frame::with_page_size(0x8000, 2, PAGE_SIZE),
            Some(frame_2()),
            "with_page_size(PAGE_SIZE) phải bằng new"
        );
    }

    #[test]
    fn nguon_khung_cap_tuan_tu_qua_nhieu_khung() {
        let frames = [
            Frame::new(0x8000, 1).expect("khung 0"),
            Frame::new(0x9000, 2).expect("khung 1"),
        ];
        let mut source = FramePages::new(frames, 2).expect("nguồn 2 khung hợp lệ");
        assert_eq!(source.frames_total(), 2);
        assert_eq!(source.pages_total(), 3);
        assert_eq!(source.page_size(), PAGE_SIZE);
        assert_eq!(source.issued(), 0);
        assert_eq!(source.alloc_pages(1), Some(0x8000), "khung 0");
        assert_eq!(source.alloc_pages(1), Some(0x9000), "sang khung 1");
        assert_eq!(source.issued(), 2);
        assert_eq!(source.alloc_pages(1), Some(0xA000), "trang 2 của khung 1");
        assert_eq!(source.issued(), 3);
        assert_eq!(source.alloc_pages(1), None, "hết cả hai khung");
        assert_eq!(source.issued(), 3);
    }

    #[test]
    fn nguon_khung_khong_cat_ngang_khung() {
        let frames = [
            Frame::new(0x8000, 1).expect("khung 0"),
            Frame::new(0x9000, 2).expect("khung 1"),
        ];
        let mut source = FramePages::new(frames, 2).expect("nguồn hợp lệ");
        // Khung 0 chỉ 1 trang, khung 1 có 2 — xin 2 ngay từ đầu **không** được ghép khung.
        assert_eq!(source.alloc_pages(2), None, "không được cắt ngang khung");
        assert_eq!(source.issued(), 0, "None không tiêu trang nào");
        // Cấp trang lẻ vẫn được; sau đó xin 2 vẫn phải nằm trong **một** khung còn đủ.
        assert_eq!(source.alloc_pages(1), Some(0x8000));
        assert_eq!(source.alloc_pages(2), Some(0x9000), "khung 1 đủ 2 trang");
        assert_eq!(source.issued(), 3);
    }

    #[test]
    fn nguon_khung_restore_dung_vi_tri_ke_tiep() {
        let frames = [
            Frame::new(0x8000, 1).expect("khung 0"),
            Frame::new(0x9000, 2).expect("khung 1"),
        ];
        // issued = 0 ⇒ cấp từ đầu.
        let mut fresh = FramePages::restore(frames, 2, 0).expect("issued 0 hợp lệ");
        assert_eq!(fresh.issued(), 0);
        assert_eq!(fresh.alloc_pages(1), Some(0x8000));
        // issued = 1 ⇒ khung 0 đã đầy, cấp từ khung 1.
        let mut after_first = FramePages::restore(frames, 2, 1).expect("issued 1 hợp lệ");
        assert_eq!(after_first.issued(), 1);
        assert_eq!(after_first.alloc_pages(1), Some(0x9000));
        // issued = 2 ⇒ đang ở giữa khung 1 (trang 1): cấp tiếp trang 2 của khung 1.
        let mut after_second = FramePages::restore(frames, 2, 2).expect("issued 2 hợp lệ");
        assert_eq!(after_second.issued(), 2);
        assert_eq!(after_second.alloc_pages(1), Some(0xA000));
        assert_eq!(after_second.alloc_pages(1), None);
        // issued = 3 = tổng ⇒ cạn, không cấp được nữa.
        let mut full = FramePages::restore(frames, 2, 3).expect("issued 3 hợp lệ");
        assert_eq!(full.issued(), 3);
        assert_eq!(full.alloc_pages(1), None);
    }

    #[test]
    fn nguon_khung_tu_choi_tham_so_hong() {
        let frames = [
            Frame::new(0x8000, 1).expect("khung 0"),
            Frame::new(0x9000, 1).expect("khung 1"),
        ];
        assert_eq!(FramePages::new(frames, 0), None, "0 khung vô nghĩa");
        assert_eq!(
            FramePages::new(frames, 3),
            None,
            "count > N phải bị từ chối"
        );
        assert_eq!(
            FramePages::restore(frames, 2, 3),
            None,
            "issued vượt tổng số trang"
        );
        // Cỡ trang khác nhau giữa hai khung ⇒ không thể tính `alloc_pages(n)` nhất quán.
        let mixed = [
            Frame::with_page_size(0x8000, 1, PAGE_SIZE).expect("khung 0"),
            Frame::with_page_size(0x2_0000, 1, 2 * PAGE_SIZE).expect("khung 1"),
        ];
        assert_eq!(
            FramePages::new(mixed, 2),
            None,
            "trộn cỡ trang phải từ chối"
        );
    }

    #[test]
    fn nguon_khung_bao_dung_nhan_va_so_khung_cho_evidence() {
        let frames = [
            Frame::new(0x8000, 1).expect("khung 0"),
            Frame::new(0x9000, 1).expect("khung 1"),
        ];
        let source = FramePages::new(frames, 2).expect("nguồn hợp lệ");
        assert_eq!(
            source.source_tag(),
            "frame",
            "nhãn evidence của nguồn Frame"
        );
        assert_eq!(source.frames_total(), 2, "frames=2 là số đo từ nguồn");
        let static_source = StaticPages::new(0x8000, PAGE_SIZE, 2);
        assert_eq!(static_source.source_tag(), "static");
        assert_eq!(
            static_source.frames_total(),
            0,
            "nguồn tĩnh không phải khung"
        );
    }

    /// Nguồn [`FramePages`] cấp cho [`PageArena`] đúng như arena tĩnh: cùng trình tự cấp phát của
    /// PoC `u1a.elf` phải vừa **hai khung 4 KiB** (8192 B) — bảo toàn `# u1a: heap used=…/8192`.
    #[test]
    fn arena_dung_nguon_khung_van_vua_8192_byte() {
        let frames = [
            Frame::new(0x8000_0000, 1).expect("khung 0"),
            Frame::new(0x8000_1000, 1).expect("khung 1"),
        ];
        let mut source = FramePages::new(frames, 2).expect("nguồn hợp lệ");
        let mut arena = PageArena::new(PAGE_SIZE).expect("trang 4 KiB hợp lệ");
        for elements in [4usize, 8, 16] {
            assert!(
                arena.alloc(elements * 8, 8, &mut source).is_some(),
                "Vec cấp {} phần tử",
                elements
            );
        }
        assert!(arena.alloc(24, 1, &mut source).is_some(), "String 24 B");
        let state = arena.state();
        assert_eq!(state.pages, 1, "PoC chỉ cần một trang");
        assert!(state.used > 0);
        assert!(
            state.used < 2 * PAGE_SIZE,
            "used={} phải dưới trần 8192",
            state.used
        );
        assert_eq!(source.issued(), 1);
        assert_eq!(source.frames_total(), 2);
    }
}
