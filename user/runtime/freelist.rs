// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-862** — bộ cấp phát **free-list thu hồi được** trên một arena liền (thuần `usize`).
//!
//! # Vì sao có tệp này
//!
//! Đường bump cũ (`bump.rs` + `page.rs`) **không thu hồi**: `dealloc` là no-op, nên `Vec`/`String`
//! dài hạn của desktop rò mỗi lần lớn/thay thế cho tới khi cạn 64 KiB (`Exit(95)`). Tệp này là
//! lõi **an toàn** (`#![forbid(unsafe_code)]`, không con trỏ, không `unsafe`) của một allocator
//! free-list: `alloc`/`dealloc`/`alloc_zeroed`, tách khối (split), gộp khối kề (coalesce), căn lề
//! tuyệt đối 1..=4096, và **fail-closed** (`None`) khi hết chỗ — không panic, không đổi trạng
//! thái khi `None`.
//!
//! Phần `unsafe` duy nhất vẫn nằm trong vùng allowlist `user/runtime/` (D2-17): `GlobalAlloc`
//! trong `lib.rs` đọc/ghi từ arena qua trait [`Memory`] (host test dùng `Vec<u8>`).
//!
//! # Hợp đồng
//!
//! * Arena là `[base, base + cap)`; `base` căn [`WORD`], `cap` bội [`WORD`], `cap ≥ MIN_FREE_BLOCK`.
//! * `alloc(size, align)` trả **offset byte** của payload (địa chỉ tuyệt đối `base + offset` căn
//!   `align`; `align` phải là luỹ thừa 2 > 0), hoặc `None` khi OOM/align hỏng — **không đổi trạng
//!   thái** khi `None` (trừ lần khởi tạo đầu tiên).
//! * `size = 0` vẫn cấp một khối thật (≥ [`MIN_FREE_BLOCK`]) để `dealloc` an toàn.
//! * `dealloc(offset)` trả khối về free list, gộp với khối trước/sau nếu đang rảnh. Cặp
//!   `(offset, layout)` do caller giữ; allocator chỉ nhận offset payload. **Hai lần free cùng một
//!   offset** (khi khối chưa được cấp lại) ⇒ `false`, **không** sửa gì (double-free-safe theo nghĩa
//!   phát hiện được; caller vẫn phải tuân `GlobalAlloc`). `dealloc` kiểm metadata ngay trước
//!   payload; caller đúng `GlobalAlloc` luôn truyền payload đã cấp. Đây **không** phải ranh giới
//!   bảo mật chống payload cố tình giả mạo back-word; offset không căn/lệch ngoài metadata hợp
//!   lệ bị từ chối (`false`).
//! * `reset` **xoá sạch** arena rồi dựng lại một khối rảnh duy nhất; mọi con trỏ cũ thành rác
//!   (cùng hợp đồng `heap_reset`: caller bảo đảm không còn con trỏ sống).
//!
//! # Bố cục khối
//!
//! ```text
//! khối:      [ header | ... | back | payload ... | ... | footer? ]
//! header  = 1 word: size (bội WORD) | FLAG_ALLOC | FLAG_PREV_ALLOC
//! back    = 1 word: offset của header (ngay trước payload; `dealloc` đọc `payload - back`)
//! free    = payload bắt đầu bằng {next, prev} (list đôi, offset hoặc NONE); word cuối = size
//! ```
//!
//! * `FLAG_PREV_ALLOC` (bit 1) cho biết khối vật lý liền trước **đã cấp** (1) hay **rảnh** (0);
//!   khi trước rảnh, word cuối khối trước là footer `size` ⇒ lùi về khối trước O(1) để gộp.
//! * Mọi khối (cấp hay rảnh) có kích thước ≥ [`MIN_FREE_BLOCK`] = 4 word (32 B trên 64-bit), bội
//!   [`WORD`] ⇒ free block luôn đủ chỗ cho header + 2 liên kết + footer.
//! * Căn lề lớn: payload `P` được căn tuyệt đối; phần đệm đầu đủ lớn thành free block (`prefix`),
//!   phần nhỏ bị "hấp thụ" vào khối cấp (thu hồi khi free); phần đuôi nhỏ cũng hấp thụ. Không có
//!   khối đệm bị rò vĩnh viễn.
//!
//! # Giới hạn có chủ ý
//!
//! * Một arena tĩnh, một luồng/khóa ngoài (`LOCK` trong `lib.rs`): tệp này **không** tự khoá; mọi
//!   hàm nhận `&mut Heap`.
//! * `Memory::load_word`/`store_word`/`zero` có kiểm biên (`None`/`false` khi tràn) — lõi trả
//!   `None`/`false` thay vì panic; trạng thái sau lỗi biên (chỉ xảy ra nếu `Memory` hỏng) là
//!   fail-closed, không hứa khôi phục.
//! * `realloc` không có lõi riêng: `GlobalAlloc::realloc` mặc định (alloc + copy + dealloc) đủ
//!   đúng; `alloc_zeroed` có lõi riêng và test host.
#![forbid(unsafe_code)]
#![allow(unexpected_cfgs)]

/// Toàn bộ mã nằm trong `active` để khi biên dịch mà **không** bật `rt_freelist` (ảnh dịch vụ
/// dùng đường bump, test host không bật cờ) module vẫn rỗng — không kéo mã chết vào ELF. Cờ
/// `rt_freelist` chỉ được khai trong `build_desktop.rs`; `#![allow(unexpected_cfgs)]` ở đầu tệp
/// giữ `-D warnings` xanh cho các ảnh không truyền `--check-cfg=cfg(rt_freelist)`.
#[cfg(any(test, rt_freelist))]
mod active {

    /// Cỡ một **word** (byte) — đơn vị của mọi header/footer/liên kết.
    pub const WORD: usize = core::mem::size_of::<usize>();

    /// Kích thước nhỏ nhất của một khối (byte): header + 2 liên kết free + footer.
    pub const MIN_FREE_BLOCK: usize = HEADER + LINKS + FOOTER;

    /// Header 1 word (size | flags).
    const HEADER: usize = WORD;
    /// Word ngay trước payload: offset header của khối.
    const BACK: usize = WORD;
    /// Hai liên kết `next`/`prev` của free block nằm đầu vùng payload.
    const LINKS: usize = 2 * WORD;
    /// Footer 1 word cuối free block: size.
    const FOOTER: usize = WORD;

    /// Khối đã cấp (1) hay đang rảnh (0).
    const FLAG_ALLOC: usize = 1;
    /// Khối vật lý liền trước đã cấp (1) hay đang rảnh (0).
    const FLAG_PREV_ALLOC: usize = 1 << 1;
    /// Hai bit cờ; phần còn lại của word là size (bội [`WORD`] ≥ 4 nên không đụng bit cờ).
    const FLAGS_MASK: usize = FLAG_ALLOC | FLAG_PREV_ALLOC;
    /// Giá trị "không có khối" trong liên kết (mọi offset hợp lệ < `cap`).
    const NONE: usize = usize::MAX;

    /// Bộ nhớ từ **từ** của arena. `lib.rs` cài bằng `unsafe` trên `ARENA`; test cài bằng `Vec<u8>`.
    ///
    /// Mỗi index là số **word** kể từ `base`; trả `None`/`false` khi ngoài biên (fail-closed).
    pub trait Memory {
        /// Số word khả dụng (phải ≥ `cap / WORD`).
        fn words(&self) -> usize;
        /// Đọc word thứ `index`; `None` nếu ngoài biên.
        fn load_word(&self, index: usize) -> Option<usize>;
        /// Ghi `value` vào word thứ `index`; `false` nếu ngoài biên.
        fn store_word(&mut self, index: usize, value: usize) -> bool;
        /// Ghi `0` vào `[offset, offset + len)`; `false` nếu ngoài biên.
        fn zero(&mut self, offset: usize, len: usize) -> bool;
    }

    /// Số đo chi tiết của arena (cho accessor mới; không thay nghĩa `heap_stats()` cũ).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Stats {
        /// Tổng byte của **khối đã cấp** (header + đệm + payload + đuôi hấp thụ).
        pub used: usize,
        /// Dung lượng arena.
        pub capacity: usize,
        /// Tổng byte của các khối rảnh (`capacity - used`).
        pub free_bytes: usize,
        /// Số khối đã cấp đang sống.
        pub blocks: usize,
        /// Số khối rảnh trong free list.
        pub free_blocks: usize,
        /// Kích thước khối rảnh lớn nhất (0 nếu không có).
        pub largest_free: usize,
        /// Tổng số lần `alloc`/`alloc_zeroed` thành công (tích luỹ).
        pub allocations: usize,
        /// Tổng số lần `dealloc` thành công (tích luỹ).
        pub deallocations: usize,
        /// Tổng số mảnh rảnh được tách ra khi chia khối (tích luỹ).
        pub splits: usize,
        /// Tổng số lần gộp khối kề (tích luỹ).
        pub coalesces: usize,
        /// `used` lớn nhất từng đạt.
        pub high_water: usize,
    }

    /// Bộ cấp phát free-list trên arena `[base, base + cap)`.
    #[derive(Clone, Debug)]
    pub struct Heap {
        base: usize,
        cap: usize,
        head: usize,
        initialized: bool,
        used: usize,
        blocks: usize,
        free_blocks: usize,
        allocations: usize,
        deallocations: usize,
        splits: usize,
        coalesces: usize,
        high_water: usize,
    }

    impl Heap {
        /// Dựng allocator rỗng trên `[base, base + cap)`; `None` ⇔ tham số hỏng (fail-closed).
        pub fn new(base: usize, cap: usize) -> Option<Self> {
            if WORD < 4 || !WORD.is_power_of_two() {
                return None;
            }
            if !base.is_multiple_of(WORD) || !cap.is_multiple_of(WORD) {
                return None;
            }
            if cap < MIN_FREE_BLOCK {
                return None;
            }
            base.checked_add(cap)?;
            Some(Self {
                base,
                cap,
                head: NONE,
                initialized: false,
                used: 0,
                blocks: 0,
                free_blocks: 0,
                allocations: 0,
                deallocations: 0,
                splits: 0,
                coalesces: 0,
                high_water: 0,
            })
        }

        /// Địa chỉ đầu arena.
        pub fn base(&self) -> usize {
            self.base
        }

        /// Dung lượng arena (byte).
        pub fn capacity(&self) -> usize {
            self.cap
        }

        /// Byte thuộc **khối đã cấp** hiện tại (cùng số `used` của accessor cũ trên đường freelist).
        pub fn used(&self) -> usize {
            self.used
        }

        /// Số word cần có trong [`Memory`].
        fn words(&self) -> usize {
            self.cap / WORD
        }

        /// Dựng khối rảnh ban đầu phủ toàn arena (một lần).
        fn initialize(&mut self, mem: &mut impl Memory) -> bool {
            if self.initialized {
                return true;
            }
            if mem.words() < self.words() {
                return false;
            }
            let cap = self.cap;
            if cap < MIN_FREE_BLOCK || !cap.is_multiple_of(WORD) {
                return false;
            }
            let ok = store_at(mem, 0, cap | FLAG_PREV_ALLOC)
                && store_at(mem, WORD, NONE)
                && store_at(mem, 2 * WORD, NONE)
                && store_at(mem, cap - FOOTER, cap);
            if !ok {
                return false;
            }
            self.head = 0;
            self.free_blocks = 1;
            self.initialized = true;
            true
        }

        /// Xoá arena rồi dựng lại **một** khối rảnh (mọi con trỏ cũ thành rác — hợp đồng `heap_reset`).
        pub fn reset(&mut self, mem: &mut impl Memory) -> bool {
            self.initialized = false;
            self.head = NONE;
            self.used = 0;
            self.blocks = 0;
            self.free_blocks = 0;
            self.allocations = 0;
            self.deallocations = 0;
            self.splits = 0;
            self.coalesces = 0;
            self.high_water = 0;
            if mem.words() < self.words() || !mem.zero(0, self.cap) {
                return false;
            }
            self.initialize(mem)
        }

        /// Cấp `size` byte căn `align` tuyệt đối; trả **offset payload** hoặc `None` (fail-closed).
        pub fn alloc(&mut self, mem: &mut impl Memory, size: usize, align: usize) -> Option<usize> {
            if align == 0 || !align.is_power_of_two() {
                return None;
            }
            if !self.initialized && !self.initialize(mem) {
                return None;
            }
            let align_eff = align.max(WORD);
            let payload_rounded = align_up(size, WORD)?;
            let mut cur = self.head;
            let mut steps = 0usize;
            let limit = self.cap / MIN_FREE_BLOCK + 2;
            while cur != NONE {
                steps += 1;
                if steps > limit {
                    return None;
                }
                if !cur.is_multiple_of(WORD)
                    || cur.checked_add(MIN_FREE_BLOCK).is_none_or(|e| e > self.cap)
                {
                    return None;
                }
                let (bsize, bflags) = header_at(mem, cur)?;
                if bflags & FLAG_ALLOC != 0 || bsize < MIN_FREE_BLOCK || !bsize.is_multiple_of(WORD)
                {
                    return None;
                }
                if cur.checked_add(bsize).is_none_or(|e| e > self.cap) {
                    return None;
                }
                if let Some(plan) = self.try_plan(cur, bsize, payload_rounded, align_eff) {
                    if !self.remove_free(mem, cur) {
                        return None;
                    }
                    return self.apply_plan(mem, plan, bflags);
                }
                cur = load_at(mem, cur + WORD)?;
            }
            None
        }

        /// Cấp `size` byte căn `align` và **zero** payload; `None` ⇔ OOM/align hỏng.
        pub fn alloc_zeroed(
            &mut self,
            mem: &mut impl Memory,
            size: usize,
            align: usize,
        ) -> Option<usize> {
            let payload = self.alloc(mem, size, align)?;
            if !mem.zero(payload, size) {
                let _ = self.dealloc(mem, payload);
                return None;
            }
            Some(payload)
        }

        /// Trả khối tại `payload` về free list; `false` ⇔ metadata trước payload không hợp lệ (kể
        /// cả free lần hai) và **không** sửa trạng thái. Caller phải truyền đúng payload đã cấp;
        /// xem giới hạn back-word ở đầu tệp.
        pub fn dealloc(&mut self, mem: &mut impl Memory, payload: usize) -> bool {
            self.dealloc_inner(mem, payload).is_some()
        }

        fn dealloc_inner(&mut self, mem: &mut impl Memory, payload: usize) -> Option<()> {
            if !self.initialized {
                return None;
            }
            if !payload.is_multiple_of(WORD) || payload >= self.cap || payload < HEADER + BACK {
                return None;
            }
            let back = payload.checked_sub(BACK)?;
            let header = load_at(mem, back)?;
            if !header.is_multiple_of(WORD) || header >= self.cap {
                return None;
            }
            let (hsize, hflags) = header_at(mem, header)?;
            if hflags & FLAG_ALLOC == 0 {
                return None;
            }
            if hsize < MIN_FREE_BLOCK || !hsize.is_multiple_of(WORD) {
                return None;
            }
            let hend = header.checked_add(hsize)?;
            if hend > self.cap {
                return None;
            }
            if header
                .checked_add(HEADER + BACK)
                .is_none_or(|x| x > payload)
            {
                return None;
            }
            if payload > hend {
                return None;
            }
            if self.used < hsize || self.blocks == 0 {
                return None;
            }
            let prev_alloc = hflags & FLAG_PREV_ALLOC != 0;
            let mut start = header;
            let mut total = hsize;
            let mut keep_prev_alloc = prev_alloc;
            let mut prev_free = false;
            if !prev_alloc {
                if header < MIN_FREE_BLOCK {
                    return None;
                }
                let psize = load_at(mem, header - FOOTER)?;
                if psize < MIN_FREE_BLOCK || !psize.is_multiple_of(WORD) || psize > header {
                    return None;
                }
                let prev = header - psize;
                if !prev.is_multiple_of(WORD) {
                    return None;
                }
                let (vsize, vflags) = header_at(mem, prev)?;
                if vsize != psize || vflags & FLAG_ALLOC != 0 {
                    return None;
                }
                if prev.checked_add(vsize)? != header {
                    return None;
                }
                start = prev;
                total = total.checked_add(psize)?;
                keep_prev_alloc = vflags & FLAG_PREV_ALLOC != 0;
                prev_free = true;
            }
            let next_off = hend;
            let mut next_free = false;
            let mut next_size = 0usize;
            if next_off < self.cap {
                let (nsize, nflags) = header_at(mem, next_off)?;
                if nsize < MIN_FREE_BLOCK || !nsize.is_multiple_of(WORD) {
                    return None;
                }
                if next_off.checked_add(nsize).is_none_or(|e| e > self.cap) {
                    return None;
                }
                if nflags & FLAG_ALLOC == 0 {
                    next_free = true;
                    next_size = nsize;
                    total = total.checked_add(nsize)?;
                }
            }
            let after = next_off.checked_add(if next_free { next_size } else { 0 })?;
            if after < self.cap {
                let (asize, aflags) = header_at(mem, after)?;
                if asize < MIN_FREE_BLOCK || !asize.is_multiple_of(WORD) {
                    return None;
                }
                if after.checked_add(asize).is_none_or(|e| e > self.cap) {
                    return None;
                }
                // Bất biến: hai khối rảnh không bao giờ kề vật lý nhau.
                if aflags & FLAG_ALLOC == 0 {
                    return None;
                }
            }

            if prev_free && !self.remove_free(mem, start) {
                return None;
            }
            if next_free && !self.remove_free(mem, next_off) {
                return None;
            }
            if !self.insert_free(mem, start, total, keep_prev_alloc) {
                return None;
            }
            if after < self.cap {
                let (asize, aflags) = header_at(mem, after)?;
                store_at(mem, after, asize | (aflags & !FLAG_PREV_ALLOC)).then_some(())?;
            }
            self.used -= hsize;
            self.blocks -= 1;
            self.deallocations = self.deallocations.saturating_add(1);
            if prev_free {
                self.coalesces = self.coalesces.saturating_add(1);
            }
            if next_free {
                self.coalesces = self.coalesces.saturating_add(1);
            }
            Some(())
        }

        /// Số đo chi tiết; `None` ⇔ danh sách rảnh hỏng (fail-closed, không đoán số).
        pub fn stats(&self, mem: &impl Memory) -> Option<Stats> {
            let mut largest_free = 0usize;
            let mut free_count = 0usize;
            let mut cur = self.head;
            let mut steps = 0usize;
            let limit = self.cap / MIN_FREE_BLOCK + 2;
            while cur != NONE {
                steps += 1;
                if steps > limit || !cur.is_multiple_of(WORD) || cur >= self.cap {
                    return None;
                }
                let (size, flags) = header_at(mem, cur)?;
                if flags & FLAG_ALLOC != 0 || size < MIN_FREE_BLOCK || !size.is_multiple_of(WORD) {
                    return None;
                }
                if cur.checked_add(size).is_none_or(|e| e > self.cap) {
                    return None;
                }
                if size > largest_free {
                    largest_free = size;
                }
                free_count += 1;
                cur = load_at(mem, cur + WORD)?;
            }
            if free_count != self.free_blocks {
                return None;
            }
            Some(Stats {
                used: self.used,
                capacity: self.cap,
                free_bytes: self.cap.saturating_sub(self.used),
                blocks: self.blocks,
                free_blocks: self.free_blocks,
                largest_free,
                allocations: self.allocations,
                deallocations: self.deallocations,
                splits: self.splits,
                coalesces: self.coalesces,
                high_water: self.high_water,
            })
        }

        /// Tính khối cấp được từ free block `[s, s+bsize)` (không sửa gì).
        fn try_plan(
            &self,
            s: usize,
            bsize: usize,
            payload_rounded: usize,
            align_eff: usize,
        ) -> Option<Plan> {
            let end = s.checked_add(bsize)?;
            if end > self.cap {
                return None;
            }
            let min_payload_abs = self
                .base
                .checked_add(s)?
                .checked_add(HEADER)?
                .checked_add(BACK)?;
            let payload_abs = align_up(min_payload_abs, align_eff)?;
            let payload = payload_abs.checked_sub(self.base)?;
            if payload.checked_sub(BACK)?.checked_sub(HEADER)? < s {
                return None;
            }
            let h_full = payload.checked_sub(BACK)?.checked_sub(HEADER)?;
            let (header, prefix) = if h_full - s >= MIN_FREE_BLOCK {
                (h_full, Some((s, h_full - s)))
            } else {
                (s, None)
            };
            if header.checked_add(HEADER)? > payload.checked_sub(BACK)? {
                return None;
            }
            let min_end = header.checked_add(MIN_FREE_BLOCK)?;
            let payload_end = payload.checked_add(payload_rounded)?;
            let mut alloc_end = if payload_end > min_end {
                payload_end
            } else {
                min_end
            };
            if alloc_end > end {
                return None;
            }
            let tail = end - alloc_end;
            let suffix = if tail >= MIN_FREE_BLOCK {
                Some((alloc_end, tail))
            } else {
                alloc_end = end;
                None
            };
            Some(Plan {
                payload,
                header,
                alloc_end,
                prefix,
                suffix,
            })
        }

        /// Ghi kết quả của [`Self::try_plan`] (free block gốc đã bị gỡ khỏi list).
        fn apply_plan(
            &mut self,
            mem: &mut impl Memory,
            plan: Plan,
            bflags: usize,
        ) -> Option<usize> {
            let prev_alloc = bflags & FLAG_PREV_ALLOC != 0;
            let alloc_prev_alloc = plan.prefix.is_none() && prev_alloc;
            let flags = FLAG_ALLOC | if alloc_prev_alloc { FLAG_PREV_ALLOC } else { 0 };
            let alloc_size = plan.alloc_end.checked_sub(plan.header)?;
            if !store_at(mem, plan.header, alloc_size | flags) {
                return None;
            }
            if !store_at(mem, plan.payload.checked_sub(BACK)?, plan.header) {
                return None;
            }
            if let Some((start, size)) = plan.suffix {
                if !self.insert_free(mem, start, size, true) {
                    return None;
                }
            } else if plan.alloc_end < self.cap {
                let (nsize, nflags) = header_at(mem, plan.alloc_end)?;
                if nsize < MIN_FREE_BLOCK || !nsize.is_multiple_of(WORD) {
                    return None;
                }
                if plan
                    .alloc_end
                    .checked_add(nsize)
                    .is_none_or(|e| e > self.cap)
                {
                    return None;
                }
                if !store_at(mem, plan.alloc_end, nsize | nflags | FLAG_PREV_ALLOC) {
                    return None;
                }
            }
            if let Some((start, size)) = plan.prefix {
                if !self.insert_free(mem, start, size, prev_alloc) {
                    return None;
                }
            }
            self.used += alloc_size;
            self.blocks += 1;
            self.allocations = self.allocations.saturating_add(1);
            self.splits = self
                .splits
                .saturating_add(plan.prefix.is_some() as usize + plan.suffix.is_some() as usize);
            if self.used > self.high_water {
                self.high_water = self.used;
            }
            Some(plan.payload)
        }

        /// Chèn khối rảnh vào đầu free list; `false` nếu tham số hỏng (fail-closed).
        fn insert_free(
            &mut self,
            mem: &mut impl Memory,
            offset: usize,
            size: usize,
            prev_alloc: bool,
        ) -> bool {
            if !offset.is_multiple_of(WORD) || size < MIN_FREE_BLOCK || !size.is_multiple_of(WORD) {
                return false;
            }
            let end = match offset.checked_add(size) {
                Some(end) => end,
                None => return false,
            };
            if end > self.cap {
                return false;
            }
            let old = self.head;
            if old != NONE {
                if !old.is_multiple_of(WORD) || old >= self.cap {
                    return false;
                }
                let (osize, oflags) = match header_at(mem, old) {
                    Some(v) => v,
                    None => return false,
                };
                if oflags & FLAG_ALLOC != 0 || osize < MIN_FREE_BLOCK || !osize.is_multiple_of(WORD)
                {
                    return false;
                }
            }
            let flags = if prev_alloc { FLAG_PREV_ALLOC } else { 0 };
            if !store_at(mem, offset, size | flags) {
                return false;
            }
            if !store_at(mem, offset + WORD, old) {
                return false;
            }
            if !store_at(mem, offset + 2 * WORD, NONE) {
                return false;
            }
            if !store_at(mem, end - FOOTER, size) {
                return false;
            }
            if old != NONE && !store_at(mem, old + 2 * WORD, offset) {
                return false;
            }
            self.head = offset;
            self.free_blocks += 1;
            true
        }

        /// Gỡ khối rảnh `offset` khỏi free list; `false` ⇔ liên kết không khớp (fail-closed).
        fn remove_free(&mut self, mem: &mut impl Memory, offset: usize) -> bool {
            if !offset.is_multiple_of(WORD) || offset >= self.cap || self.free_blocks == 0 {
                return false;
            }
            let next = match load_at(mem, offset + WORD) {
                Some(v) => v,
                None => return false,
            };
            let prev = match load_at(mem, offset + 2 * WORD) {
                Some(v) => v,
                None => return false,
            };
            if prev == NONE {
                if self.head != offset {
                    return false;
                }
            } else {
                if !prev.is_multiple_of(WORD) || prev >= self.cap {
                    return false;
                }
                let (psize, pflags) = match header_at(mem, prev) {
                    Some(v) => v,
                    None => return false,
                };
                if pflags & FLAG_ALLOC != 0 || psize < MIN_FREE_BLOCK || !psize.is_multiple_of(WORD)
                {
                    return false;
                }
                if prev.checked_add(psize).is_none_or(|e| e > self.cap) {
                    return false;
                }
                match load_at(mem, prev + WORD) {
                    Some(v) if v == offset => {}
                    _ => return false,
                }
            }
            if next != NONE {
                if !next.is_multiple_of(WORD) || next >= self.cap {
                    return false;
                }
                let (nsize, nflags) = match header_at(mem, next) {
                    Some(v) => v,
                    None => return false,
                };
                if nflags & FLAG_ALLOC != 0 || nsize < MIN_FREE_BLOCK || !nsize.is_multiple_of(WORD)
                {
                    return false;
                }
                if next.checked_add(nsize).is_none_or(|e| e > self.cap) {
                    return false;
                }
                match load_at(mem, next + 2 * WORD) {
                    Some(v) if v == offset => {}
                    _ => return false,
                }
            }
            if prev == NONE {
                self.head = next;
            } else if !store_at(mem, prev + WORD, next) {
                return false;
            }
            if next != NONE && !store_at(mem, next + 2 * WORD, prev) {
                return false;
            }
            self.free_blocks -= 1;
            true
        }
    }

    /// Kết quả tính toán của một lần chia free block.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Plan {
        payload: usize,
        header: usize,
        alloc_end: usize,
        prefix: Option<(usize, usize)>,
        suffix: Option<(usize, usize)>,
    }

    fn align_up(value: usize, align: usize) -> Option<usize> {
        let mask = align.checked_sub(1)?;
        value.checked_add(mask).map(|v| v & !mask)
    }

    fn load_at(mem: &impl Memory, offset: usize) -> Option<usize> {
        if !offset.is_multiple_of(WORD) {
            return None;
        }
        mem.load_word(offset / WORD)
    }

    fn store_at(mem: &mut impl Memory, offset: usize, value: usize) -> bool {
        if !offset.is_multiple_of(WORD) {
            return false;
        }
        mem.store_word(offset / WORD, value)
    }

    fn header_at(mem: &impl Memory, offset: usize) -> Option<(usize, usize)> {
        let word = load_at(mem, offset)?;
        let size = word & !FLAGS_MASK;
        let flags = word & FLAGS_MASK;
        if !size.is_multiple_of(WORD) {
            return None;
        }
        Some((size, flags))
    }

    #[cfg(test)]
    mod tests {
        use std::vec;
        use std::vec::Vec;

        use super::*;

        const BASE: usize = 0x1000_0000;
        const CAP: usize = 16 * 1024;

        struct TestMem {
            guard: usize,
            bytes: Vec<u8>,
            cap: usize,
        }

        impl TestMem {
            fn new(cap: usize) -> Self {
                let guard = 64;
                Self {
                    guard,
                    bytes: vec![0xA5; guard + cap + guard],
                    cap,
                }
            }

            fn arena(&self) -> &[u8] {
                &self.bytes[self.guard..self.guard + self.cap]
            }

            fn arena_mut(&mut self) -> &mut [u8] {
                &mut self.bytes[self.guard..self.guard + self.cap]
            }

            fn write(&mut self, offset: usize, data: &[u8]) {
                self.arena_mut()[offset..offset + data.len()].copy_from_slice(data);
            }

            fn read(&self, offset: usize, len: usize) -> &[u8] {
                &self.arena()[offset..offset + len]
            }

            fn guards_intact(&self) -> bool {
                self.bytes[..self.guard].iter().all(|&b| b == 0xA5)
                    && self.bytes[self.guard + self.cap..]
                        .iter()
                        .all(|&b| b == 0xA5)
            }
        }

        impl Memory for TestMem {
            fn words(&self) -> usize {
                self.cap / WORD
            }

            fn load_word(&self, index: usize) -> Option<usize> {
                if index >= self.words() {
                    return None;
                }
                let start = self.guard + index * WORD;
                let mut buf = [0u8; WORD];
                buf.copy_from_slice(&self.bytes[start..start + WORD]);
                Some(usize::from_ne_bytes(buf))
            }

            fn store_word(&mut self, index: usize, value: usize) -> bool {
                if index >= self.words() {
                    return false;
                }
                let start = self.guard + index * WORD;
                self.bytes[start..start + WORD].copy_from_slice(&value.to_ne_bytes());
                true
            }

            fn zero(&mut self, offset: usize, len: usize) -> bool {
                let end = match offset.checked_add(len) {
                    Some(end) => end,
                    None => return false,
                };
                if end > self.cap {
                    return false;
                }
                self.arena_mut()[offset..end].fill(0);
                true
            }
        }

        fn heap(cap: usize) -> (Heap, TestMem) {
            let mem = TestMem::new(cap);
            let heap = Heap::new(BASE, cap).expect("arena hợp lệ");
            (heap, mem)
        }

        /// Bất biến toàn arena: chuỗi khối phủ kín `[0, cap)`, cờ `PREV_ALLOC` đúng, footer đúng,
        /// free list khớp tập khối rảnh, `used`/`free_bytes` khớp, không hai khối rảnh kề nhau.
        fn validate(heap: &Heap, mem: &TestMem) -> Result<(), &'static str> {
            if !heap.initialized {
                return Err("chưa khởi tạo");
            }
            if !mem.guards_intact() {
                return Err("ghi ra ngoài arena");
            }
            let mut off = 0usize;
            let mut prev_free = false;
            let mut sum_alloc = 0usize;
            let mut sum_free = 0usize;
            let mut alloc_count = 0usize;
            let mut free_offsets: Vec<usize> = Vec::new();
            while off < heap.cap {
                if !off.is_multiple_of(WORD) {
                    return Err("offset lệch word");
                }
                let (size, flags) = header_at(mem, off).ok_or("header ngoài biên")?;
                if size < MIN_FREE_BLOCK || !size.is_multiple_of(WORD) {
                    return Err("size khối hỏng");
                }
                let end = off.checked_add(size).ok_or("tràn offset")?;
                if end > heap.cap {
                    return Err("khối vượt cap");
                }
                let allocated = flags & FLAG_ALLOC != 0;
                let prev_alloc = flags & FLAG_PREV_ALLOC != 0;
                if off == 0 && !prev_alloc {
                    return Err("khối đầu thiếu PREV_ALLOC");
                }
                if off != 0 && prev_alloc == prev_free {
                    return Err("PREV_ALLOC lệch khối trước");
                }
                if allocated {
                    sum_alloc += size;
                    alloc_count += 1;
                } else {
                    if prev_free {
                        return Err("hai khối rảnh kề nhau");
                    }
                    sum_free += size;
                    free_offsets.push(off);
                    if load_at(mem, end - FOOTER) != Some(size) {
                        return Err("footer sai");
                    }
                }
                prev_free = !allocated;
                off = end;
            }
            if off != heap.cap {
                return Err("khối cuối không phủ hết cap");
            }
            if sum_alloc != heap.used {
                return Err("used lệch tổng khối cấp");
            }
            if sum_free != heap.cap - heap.used {
                return Err("free_bytes lệch");
            }
            if alloc_count != heap.blocks {
                return Err("blocks lệch");
            }
            let mut seen: Vec<usize> = Vec::new();
            let mut cur = heap.head;
            let mut prev = NONE;
            let limit = heap.cap / MIN_FREE_BLOCK + 2;
            while cur != NONE {
                if seen.len() > limit || seen.contains(&cur) {
                    return Err("chu trình free list");
                }
                let (size, flags) = header_at(mem, cur).ok_or("node free hỏng")?;
                if flags & FLAG_ALLOC != 0 || size < MIN_FREE_BLOCK || !size.is_multiple_of(WORD) {
                    return Err("node free không phải khối rảnh");
                }
                let next = load_at(mem, cur + WORD).ok_or("next ngoài biên")?;
                let back = load_at(mem, cur + 2 * WORD).ok_or("prev ngoài biên")?;
                if back != prev {
                    return Err("prev link sai");
                }
                seen.push(cur);
                prev = cur;
                cur = next;
            }
            if seen.len() != heap.free_blocks {
                return Err("free_blocks lệch");
            }
            if seen.len() != free_offsets.len() {
                return Err("free list thiếu khối");
            }
            for off in &free_offsets {
                if !seen.contains(off) {
                    return Err("khối rảnh không ở free list");
                }
            }
            if heap.used > heap.high_water {
                return Err("high_water thấp hơn used");
            }
            Ok(())
        }

        fn write_pattern(mem: &mut TestMem, offset: usize, size: usize, seed: u8) {
            let data: Vec<u8> = (0..size)
                .map(|i| seed.wrapping_add((i as u8).wrapping_mul(31)))
                .collect();
            mem.write(offset, &data);
        }

        fn check_pattern(mem: &TestMem, offset: usize, size: usize, seed: u8) -> bool {
            (0..size).all(|i| {
                mem.read(offset + i, 1)[0] == seed.wrapping_add((i as u8).wrapping_mul(31))
            })
        }

        #[test]
        fn tham_so_arena_hong_bi_tu_choi() {
            assert!(Heap::new(BASE, WORD).is_none());
            assert!(Heap::new(BASE, MIN_FREE_BLOCK - WORD).is_none());
            assert!(Heap::new(BASE + 1, CAP).is_none());
            let cap = MIN_FREE_BLOCK + WORD;
            assert!(Heap::new(usize::MAX - MIN_FREE_BLOCK, cap).is_none());
            assert!(Heap::new(BASE, MIN_FREE_BLOCK).is_some());
        }

        #[test]
        fn memory_qua_nho_fail_closed() {
            let mut mem = TestMem::new(64);
            let mut heap = Heap::new(BASE, 256).expect("heap hợp lệ theo tham số");
            assert_eq!(heap.alloc(&mut mem, 8, 8), None);
            assert_eq!(
                heap.stats(&mem),
                Some(Stats {
                    used: 0,
                    capacity: 256,
                    free_bytes: 256,
                    blocks: 0,
                    free_blocks: 0,
                    largest_free: 0,
                    allocations: 0,
                    deallocations: 0,
                    splits: 0,
                    coalesces: 0,
                    high_water: 0
                })
            );
            assert!(mem.guards_intact());
        }

        #[test]
        fn can_le_1_den_4096_va_tra_khoi_day_du() {
            for shift in 0..=12 {
                let align = 1usize << shift;
                let (mut heap, mut mem) = heap(64 * 1024);
                let offset = heap
                    .alloc(&mut mem, 17, align)
                    .unwrap_or_else(|| panic!("align {align} phải cấp được"));
                assert_eq!(((BASE + offset) % align), 0, "align {align}");
                assert!(offset + 17 <= heap.capacity());
                write_pattern(&mut mem, offset, 17, 7);
                assert_eq!(validate(&heap, &mem), Ok(()));
                assert!(heap.dealloc(&mut mem, offset));
                assert_eq!(validate(&heap, &mem), Ok(()));
                let stats = heap.stats(&mem).expect("stats hợp lệ");
                assert_eq!(stats.used, 0);
                assert_eq!(stats.blocks, 0);
                assert_eq!(stats.free_blocks, 1);
                assert_eq!(stats.largest_free, heap.capacity());
            }
        }

        #[test]
        fn can_le_voi_base_khong_can_trang() {
            let base = 0x1000_0008usize;
            for shift in 0..=12 {
                let align = 1usize << shift;
                let mut mem = TestMem::new(64 * 1024);
                let mut heap = Heap::new(base, 64 * 1024).expect("base căn WORD");
                let offset = heap.alloc(&mut mem, 9, align).expect("cấp được");
                assert_eq!((base + offset) % align, 0, "align {align}");
                assert_eq!(validate(&heap, &mem), Ok(()));
                assert!(heap.dealloc(&mut mem, offset));
                assert_eq!(validate(&heap, &mem), Ok(()));
                assert_eq!(heap.stats(&mem).map(|s| s.used), Some(0));
            }
        }

        #[test]
        fn align_hong_va_qua_lon_fail_closed_khong_doi_trang_thai() {
            let (mut heap, mut mem) = heap(1024);
            let seed = heap.alloc(&mut mem, 8, 8).expect("khởi tạo");
            assert!(heap.dealloc(&mut mem, seed));
            let before = heap.stats(&mem).expect("stats");
            for align in [0usize, 3, 5, 6, 12, 100] {
                assert_eq!(heap.alloc(&mut mem, 8, align), None);
            }
            assert_eq!(heap.alloc(&mut mem, 8, 1usize << 62), None);
            assert_eq!(heap.alloc(&mut mem, usize::MAX, 8), None);
            assert_eq!(heap.alloc(&mut mem, 4096, 8), None);
            assert_eq!(heap.stats(&mem), Some(before));
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert!(heap.alloc(&mut mem, 8, 8).is_some());
        }

        #[test]
        fn cap_dung_bang_min_free_block_va_bien_cuoi() {
            let (mut heap, mut mem) = heap(MIN_FREE_BLOCK);
            let p = heap.alloc(&mut mem, 0, 8).expect("size 0 vẫn cấp khối");
            assert_eq!(p, 2 * WORD);
            assert_eq!(heap.stats(&mem).map(|s| s.used), Some(MIN_FREE_BLOCK));
            assert_eq!(heap.alloc(&mut mem, 0, 8), None);
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert!(heap.dealloc(&mut mem, p));
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert_eq!(heap.stats(&mem).map(|s| s.used), Some(0));
            let one = heap.alloc(&mut mem, 1, 8).expect("vừa cap sau khi free");
            assert_eq!(one, 2 * WORD);
            assert!(heap.dealloc(&mut mem, one));
            assert_eq!(validate(&heap, &mem), Ok(()));
        }

        #[test]
        fn size_0_va_align_back_offset_can_le() {
            // align 32: payload 32, header 0, back tại 24, khối [0, 32) — payload chạm cuối khối.
            let (mut heap, mut mem) = heap(256);
            let p = heap.alloc(&mut mem, 0, 32).expect("size 0 align 32");
            assert_eq!(p, 32);
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert!(heap.dealloc(&mut mem, p));
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert_eq!(heap.stats(&mem).map(|s| s.used), Some(0));
            // align 64: prefix 48 B là free block, khối cấp bắt đầu tại 48.
            let p = heap.alloc(&mut mem, 0, 64).expect("size 0 align 64");
            assert_eq!(p, 64);
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert!(heap.dealloc(&mut mem, p));
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert_eq!(heap.stats(&mem).map(|s| s.used), Some(0));
        }

        #[test]
        fn alloc_tai_su_dung_va_split_phan_du() {
            let (mut heap, mut mem) = heap(4096);
            let a = heap.alloc(&mut mem, 100, 8).expect("A");
            let b = heap.alloc(&mut mem, 50, 8).expect("B");
            assert!(b > a);
            write_pattern(&mut mem, a, 100, 1);
            write_pattern(&mut mem, b, 50, 2);
            assert_eq!(validate(&heap, &mem), Ok(()));
            let stats = heap.stats(&mem).expect("stats");
            assert_eq!(stats.blocks, 2);
            assert!(stats.splits >= 1, "phải tách từ khối rảnh lớn");
            assert!(stats.free_blocks >= 1);
            assert!(stats.used > 150);
            // Free A: khối B còn sống, A quay lại free list và được tái dùng.
            assert!(heap.dealloc(&mut mem, a));
            assert!(check_pattern(&mem, b, 50, 2), "B còn nguyên sau khi free A");
            let c = heap.alloc(&mut mem, 80, 8).expect("C tái dùng A");
            assert_eq!(c, a, "first-fit phải lấy lại đúng khối A");
            write_pattern(&mut mem, c, 80, 3);
            assert!(check_pattern(&mem, b, 50, 2));
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert!(heap.dealloc(&mut mem, b));
            assert!(heap.dealloc(&mut mem, c));
            assert_eq!(validate(&heap, &mem), Ok(()));
            let stats = heap.stats(&mem).expect("stats");
            assert_eq!(stats.used, 0);
            assert_eq!(stats.free_blocks, 1);
            assert_eq!(stats.largest_free, 4096);
        }

        const COALESCE_CAP: usize = 3 * 272;

        fn coalesce_setup() -> (Heap, TestMem, [usize; 3]) {
            let (mut heap, mut mem) = heap(COALESCE_CAP);
            let a = heap.alloc(&mut mem, 256, 8).expect("A");
            let b = heap.alloc(&mut mem, 256, 8).expect("B");
            let c = heap.alloc(&mut mem, 256, 8).expect("C");
            write_pattern(&mut mem, a, 256, 11);
            write_pattern(&mut mem, b, 256, 22);
            write_pattern(&mut mem, c, 256, 33);
            assert_eq!(validate(&heap, &mem), Ok(()));
            let stats = heap.stats(&mem).expect("stats");
            assert_eq!(stats.used, COALESCE_CAP);
            assert_eq!(stats.free_blocks, 0);
            (heap, mem, [a, b, c])
        }

        #[test]
        fn gop_khoi_ke_sau_khi_free() {
            // Gộp phải: free B rồi C ⇒ vùng B+C đủ cho 400 B (không khối đơn nào đủ).
            let (mut heap, mut mem, [a, b, c]) = coalesce_setup();
            let before = heap.stats(&mem).expect("stats");
            assert!(heap.dealloc(&mut mem, b));
            assert_eq!(heap.alloc(&mut mem, 400, 8), None, "B đơn lẻ chưa đủ 400 B");
            let after_b = heap.stats(&mem).expect("stats");
            assert!(after_b.used < before.used);
            assert!(heap.dealloc(&mut mem, c));
            let d = heap.alloc(&mut mem, 400, 8).expect("B+C gộp đủ 400 B");
            assert!(d >= b && d < c + 256);
            assert!(check_pattern(&mem, a, 256, 11), "A không bị đụng");
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert!(heap.dealloc(&mut mem, a));
            assert!(heap.dealloc(&mut mem, d));
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert_eq!(heap.stats(&mem).map(|s| s.free_blocks), Some(1));

            // Gộp trái: free A rồi B ⇒ A+B đủ cho 400 B.
            let (mut heap, mut mem, [a, b, c]) = coalesce_setup();
            assert!(heap.dealloc(&mut mem, a));
            assert_eq!(heap.alloc(&mut mem, 400, 8), None);
            assert!(heap.dealloc(&mut mem, b));
            let d = heap.alloc(&mut mem, 400, 8).expect("A+B gộp đủ 400 B");
            assert!(d >= a && d < b + 256);
            assert!(check_pattern(&mem, c, 256, 33), "C không bị đụng");
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert!(heap.dealloc(&mut mem, c));
            assert!(heap.dealloc(&mut mem, d));
            assert_eq!(heap.stats(&mem).map(|s| s.free_blocks), Some(1));

            // Gộp cả hai bên: free B, C rồi A ⇒ A+B+C đủ cho 700 B.
            let (mut heap, mut mem, [a, b, c]) = coalesce_setup();
            assert!(heap.dealloc(&mut mem, b));
            assert!(heap.dealloc(&mut mem, c));
            assert!(heap.dealloc(&mut mem, a));
            let stats = heap.stats(&mem).expect("stats");
            assert_eq!(stats.free_blocks, 1);
            assert_eq!(stats.used, 0);
            assert_eq!(stats.largest_free, COALESCE_CAP);
            let d = heap.alloc(&mut mem, 700, 8).expect("A+B+C gộp đủ 700 B");
            assert!(d >= a && d <= c + 256);
            assert_eq!(validate(&heap, &mem), Ok(()));
            let _ = b;
        }

        #[test]
        fn moi_thu_tu_free_deu_gop_thanh_mot_khoi_rinh() {
            let orders: [[usize; 3]; 6] = [
                [0, 1, 2],
                [0, 2, 1],
                [1, 0, 2],
                [1, 2, 0],
                [2, 0, 1],
                [2, 1, 0],
            ];
            for order in orders {
                let (mut heap, mut mem, blocks) = coalesce_setup();
                for &index in &order {
                    assert!(heap.dealloc(&mut mem, blocks[index]), "thứ tự {order:?}");
                    assert_eq!(validate(&heap, &mem), Ok(()), "thứ tự {order:?}");
                }
                let stats = heap.stats(&mem).expect("stats");
                assert_eq!(stats.used, 0, "thứ tự {order:?}");
                assert_eq!(stats.free_blocks, 1, "thứ tự {order:?}");
                assert_eq!(stats.largest_free, COALESCE_CAP, "thứ tự {order:?}");
                assert_eq!(
                    stats.coalesces, 2,
                    "mỗi lần free gộp tối đa 2 khối: {order:?}"
                );
                let full = heap
                    .alloc(&mut mem, COALESCE_CAP - 64, 8)
                    .expect("gần kín arena");
                assert!(full < COALESCE_CAP);
                assert_eq!(validate(&heap, &mem), Ok(()));
                assert!(heap.dealloc(&mut mem, full));
                assert_eq!(heap.stats(&mem).map(|s| s.used), Some(0));
                assert_eq!(validate(&heap, &mem), Ok(()));
            }
        }

        #[test]
        fn zeroed_va_tai_su_dung_khong_de_lai_du_lieu_cu() {
            let (mut heap, mut mem) = heap(2048);
            let layout_size = 64usize;
            let a = heap.alloc(&mut mem, layout_size, 16).expect("A");
            write_pattern(&mut mem, a, layout_size, 0xAA);
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert!(heap.dealloc(&mut mem, a));
            let b = heap
                .alloc_zeroed(&mut mem, layout_size, 16)
                .expect("alloc_zeroed tái dùng");
            assert_eq!(b, a, "phải tái dùng đúng khối vừa free");
            assert!(mem.read(b, layout_size).iter().all(|&byte| byte == 0));
            assert_eq!(validate(&heap, &mem), Ok(()));
            // Ghi đè rồi free, alloc_zeroed lần nữa vẫn sạch.
            write_pattern(&mut mem, b, layout_size, 0x55);
            assert!(heap.dealloc(&mut mem, b));
            let c = heap.alloc_zeroed(&mut mem, 13, 1).expect("size lẻ");
            assert!(mem.read(c, 13).iter().all(|&byte| byte == 0));
            assert_eq!(validate(&heap, &mem), Ok(()));
            // size 0: vẫn là payload hợp lệ (không đọc byte).
            let z = heap.alloc_zeroed(&mut mem, 0, 64).expect("size 0");
            assert_eq!((BASE + z) % 64, 0);
            assert!(heap.dealloc(&mut mem, z));
            assert!(heap.dealloc(&mut mem, c));
            assert_eq!(heap.stats(&mem).map(|s| s.used), Some(0));
            let stats = heap.stats(&mem).expect("stats");
            assert_eq!(stats.allocations, 4);
            assert_eq!(stats.deallocations, 4);
        }

        #[test]
        fn double_free_va_offset_rac_khong_corrupt() {
            let (mut heap, mut mem) = heap(2048);
            let a = heap.alloc(&mut mem, 40, 8).expect("A");
            let b = heap.alloc(&mut mem, 40, 8).expect("B");
            write_pattern(&mut mem, a, 40, 1);
            write_pattern(&mut mem, b, 40, 2);
            assert!(heap.dealloc(&mut mem, a));
            let after_first = heap.stats(&mem).expect("stats");
            assert!(!heap.dealloc(&mut mem, a), "free lần hai phải bị từ chối");
            assert_eq!(heap.stats(&mem), Some(after_first));
            assert_eq!(validate(&heap, &mem), Ok(()));
            for bad in [0usize, 1, WORD, 2 * WORD, a + 1, 2048, 2049, usize::MAX] {
                assert!(!heap.dealloc(&mut mem, bad), "offset rác {bad}");
            }
            assert_eq!(heap.stats(&mem), Some(after_first));
            assert!(check_pattern(&mem, b, 40, 2));
            // Free B (gộp với A) rồi double-free A/B đều bị từ chối.
            assert!(heap.dealloc(&mut mem, b));
            let merged = heap.stats(&mem).expect("stats");
            assert_eq!(merged.used, 0);
            assert!(!heap.dealloc(&mut mem, a));
            assert!(!heap.dealloc(&mut mem, b));
            assert_eq!(heap.stats(&mem), Some(merged));
            assert_eq!(validate(&heap, &mem), Ok(()));
            // Vẫn cấp phát bình thường sau các lời gọi rác.
            let c = heap.alloc(&mut mem, 40, 8).expect("C");
            assert!(heap.dealloc(&mut mem, c));
            assert_eq!(validate(&heap, &mem), Ok(()));
        }

        #[test]
        fn oom_fail_closed_khong_doi_trang_thai_va_tai_dung_sau_khi_free() {
            let (mut heap, mut mem) = heap(256);
            let mut live = Vec::new();
            while let Some(p) = heap.alloc(&mut mem, 48, 8) {
                live.push(p);
            }
            assert!(!live.is_empty());
            let full = heap.stats(&mem).expect("stats");
            assert!(full.used <= 256);
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert_eq!(heap.alloc(&mut mem, 48, 8), None);
            assert_eq!(heap.alloc(&mut mem, 1000, 8), None);
            assert_eq!(heap.alloc(&mut mem, 8, 4096), None);
            assert_eq!(
                heap.stats(&mem),
                Some(full),
                "OOM không được đổi trạng thái"
            );
            let first = live.remove(0);
            assert!(heap.dealloc(&mut mem, first));
            let after_free = heap.stats(&mem).expect("stats");
            assert!(after_free.used < full.used);
            let reused = heap
                .alloc(&mut mem, 48, 8)
                .expect("tái dùng đúng khối vừa free");
            assert_eq!(reused, first);
            assert_eq!(heap.stats(&mem).map(|s| s.used), Some(full.used));
            for p in live {
                assert!(heap.dealloc(&mut mem, p));
            }
            assert!(heap.dealloc(&mut mem, reused));
            let stats = heap.stats(&mem).expect("stats");
            assert_eq!(stats.used, 0);
            assert_eq!(stats.free_blocks, 1);
            assert_eq!(stats.largest_free, 256);
            assert_eq!(validate(&heap, &mem), Ok(()));
        }

        #[test]
        fn reset_xoa_arena_va_con_tro_cu_khong_pha_heap() {
            let (mut heap, mut mem) = heap(2048);
            let a = heap.alloc(&mut mem, 128, 16).expect("A");
            let b = heap.alloc(&mut mem, 64, 8).expect("B");
            write_pattern(&mut mem, a, 128, 9);
            write_pattern(&mut mem, b, 64, 10);
            assert!(heap.reset(&mut mem));
            assert_eq!(validate(&heap, &mem), Ok(()));
            let stats = heap.stats(&mem).expect("stats");
            assert_eq!(stats.used, 0);
            assert_eq!(stats.free_blocks, 1);
            assert_eq!(stats.largest_free, 2048);
            assert_eq!(stats.allocations, 0);
            assert!(
                !heap.dealloc(&mut mem, a),
                "con trỏ cũ sau reset phải bị từ chối"
            );
            assert!(!heap.dealloc(&mut mem, b));
            assert_eq!(validate(&heap, &mem), Ok(()));
            let c = heap.alloc(&mut mem, 32, 8).expect("cấp lại sau reset");
            write_pattern(&mut mem, c, 32, 11);
            assert_eq!(validate(&heap, &mem), Ok(()));
            assert!(heap.dealloc(&mut mem, c));
            assert_eq!(validate(&heap, &mem), Ok(()));
        }

        #[test]
        fn stress_ngau_nhien_tat_dinh() {
            for seed in [0x1234_5678_9abc_def0u64, 0x0bad_f00d_cafe_beef] {
                let mut rng = seed;
                let (mut heap, mut mem) = heap(CAP);
                let mut live: Vec<(usize, usize, u8)> = Vec::new();
                let mut next_id = 0u8;
                for step in 0..2500 {
                    let op = next_rand(&mut rng) % 100;
                    let mut last_op = String::new();
                    if op < 55 || live.is_empty() {
                        let size = (next_rand(&mut rng) % 600) as usize;
                        let shift = (next_rand(&mut rng) % 13) as u32;
                        let align = 1usize << shift;
                        let zeroed = next_rand(&mut rng).is_multiple_of(5);
                        let before = heap.stats(&mem).expect("stats");
                        let result = if zeroed {
                            heap.alloc_zeroed(&mut mem, size, align)
                        } else {
                            heap.alloc(&mut mem, size, align)
                        };
                        match result {
                            Some(offset) => {
                                assert_eq!((BASE + offset) % align, 0);
                                assert!(offset + size <= CAP);
                                for &(other, other_size, _) in &live {
                                    let overlap = if size == 0 {
                                        offset >= other && offset < other + other_size
                                            || other_size == 0 && offset == other
                                    } else {
                                        offset < other + other_size && other < offset + size
                                    };
                                    assert!(!overlap, "chồng lấn offset {offset}/{other}");
                                }
                                if zeroed {
                                    assert!(mem.read(offset, size).iter().all(|&b| b == 0));
                                }
                                last_op = format!(
                                    "alloc off={offset} size={size} align={align} zero={zeroed}"
                                );
                                next_id = next_id.wrapping_add(1);
                                write_pattern(&mut mem, offset, size, next_id);
                                live.push((offset, size, next_id));
                            }
                            None => {
                                assert_eq!(heap.stats(&mem), Some(before), "OOM đổi trạng thái");
                            }
                        }
                    } else if op < 90 {
                        let index = (next_rand(&mut rng) as usize) % live.len();
                        let (offset, size, seed_byte) = live.swap_remove(index);
                        if !check_pattern(&mem, offset, size, seed_byte) {
                            eprintln!("step seed={seed:x} free idx={index} offset={offset} size={size} seed_byte={seed_byte} live={live:?} stats={:?}", heap.stats(&mem));
                            panic!("payload hỏng");
                        }
                        assert!(heap.dealloc(&mut mem, offset), "free khối sống thất bại");
                    } else {
                        // Thăm dò double-free trên offset đã free (nếu có) hoặc offset rác.
                        let salt = (next_rand(&mut rng) as usize) % 97;
                        let bogus = (salt * WORD) % CAP;
                        if live.iter().any(|&(offset, _, _)| offset == bogus) {
                            continue;
                        }
                        let before = heap.stats(&mem).expect("stats");
                        assert!(
                            !heap.dealloc(&mut mem, bogus),
                            "offset rác {bogus} không được free (step {step})"
                        );
                        assert_eq!(heap.stats(&mem), Some(before));
                    }
                    validate(&heap, &mem).expect("bất biến heap");
                    for &(lo, ls, lse) in &live {
                        if !check_pattern(&mem, lo, ls, lse) {
                            eprintln!("CORRUPT step={step} seed={seed:x} op={op} last={last_op} live_off={lo} live_size={ls} live_seed={lse}");
                            eprintln!("live={live:?}");
                            eprintln!("stats={:?}", heap.stats(&mem));
                            panic!("live payload hỏng sau op");
                        }
                    }
                }
                for (offset, size, seed_byte) in live.drain(..) {
                    assert!(check_pattern(&mem, offset, size, seed_byte));
                    assert!(heap.dealloc(&mut mem, offset));
                    validate(&heap, &mem).expect("bất biến khi xả cuối");
                }
                let stats = heap.stats(&mem).expect("stats");
                assert_eq!(stats.used, 0);
                assert_eq!(stats.free_blocks, 1);
                assert_eq!(stats.largest_free, CAP);
                assert_eq!(stats.blocks, 0);
                assert_eq!(validate(&heap, &mem), Ok(()));
            }
        }

        fn next_rand(state: &mut u64) -> u64 {
            let mut x = *state;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *state = x;
            x
        }
    }
}

#[cfg(any(test, rt_freelist))]
pub use active::*;
