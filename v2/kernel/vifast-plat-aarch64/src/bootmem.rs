// SPDX-License-Identifier: MIT OR Apache-2.0
//! **Arena bảng trang boot** — nguồn frame cho [`PageTable`] trên đường boot aarch64 (KT-249).
//!
//! # KT-338a — arena **ngoài ảnh**, không còn `static` trong `.bss`
//!
//! Trước KT-338a arena là `static [AtomicU64; 44 × 512]` trong `.bss` (180.224 B): ảnh aarch64
//! dùng **233.704 / 262.144 B** `.data+.bss` (89,2 % trần I7) và **không còn chỗ** cho
//! `vifast-core::Machine` (KT-338b). Từ KT-338a:
//!
//! - arena nằm ở **RAM thật ngay sau ảnh** (`__kernel_end`, căn 4 KiB) — vùng
//!   [`boot_ram_bytes`] byte **ngoài** mọi section của ELF, map **identity** (`VA == PA`) nên
//!   `TableMemory` vẫn đọc/ghi entry bằng atomics như trước;
//! - vị trí do **linker** quyết định lúc chạy (`__kernel_end`), không phải hằng viết tay;
//! - bốn **trang DMA động** của `virtio-blk`/`net`/`gpu`/`input` cấp từ chính arena
//!   ([`alloc_boot_frame`]) — không còn `static` 4 × 4 KiB trong `.bss`.
//!
//! Nhờ vậy `.data+.bss` của ảnh aarch64 hạ xuống **dưới 64 KiB** (đo ở
//! `v2/test/boot/budget-aarch64.sh`, journal `kt338a-bss.md`), trần I7 **không** bị nới.
//!
//! # Vì sao **không** có `unsafe`
//!
//! Cách thông thường là `static mut [u8; N]` (hoặc `UnsafeCell` + `unsafe impl Sync`) rồi truy cập
//! bằng con trỏ thô — cả hai đều cần `unsafe`. Tệp này **không** làm vậy: arena là một mảng
//! [`AtomicU64`] do [`crate::asm::arena_words`] dựng trên **VA đã map** của vùng RAM boot, nên
//!
//! - đọc/ghi entry đi qua `load`/`store` (`Relaxed` — boot một hart, không có tranh chấp);
//! - bộ cấp phát là bộ đếm `static` [`SharedBootMemory`] (không `static mut`);
//! - không có con trỏ thô nào trong tệp này ⇒ crate vẫn `#![deny(unsafe_code)]` ngoài
//!   [`crate::asm`] (D2-17).
//!
//! Đây không phải "né luật": `TableMemory` là hợp đồng **dữ liệu** (đọc/ghi 512 entry 8 B của
//! một frame), và một mảng `AtomicU64` căn trang **là** bộ nhớ đó — không cần `unsafe` để mô tả.
//!
//! # "Frame cấp lần đầu phải sạch"
//!
//! `.bss` được `_start` zero, nhưng vùng RAM sau ảnh thì **không** ai zero hộ. `PageTable::new`
//! và mọi lần cấp bảng mới đều gọi [`TableMemory::zero_frame`] trước khi dùng, nên bảng trang
//! vẫn sạch tuyệt đối; riêng frame DMA (cấp thủ công qua [`alloc_boot_frame`]) được
//! [`crate::asm`] zero **tại chỗ** trước khi giao cho driver.
//!
//! # Free-list thật (KT-457) — bitmap 128 bit, lock-free, fail-closed
//!
//! Trước KT-457 `free_frame` là **no-op**: `PageTable::unmap` (bảng rỗng bị thu hồi) và
//! `PageTable::destroy` gọi `free_frame` nhưng frame **không** về nguồn ⇒ mốc 2c tiêu gần hết
//! arena. Từ KT-457:
//!
//! - mỗi frame một bit; `alloc_frame` **giữ nguyên thứ tự bump** của ảnh trước KT-457 (nhiều chỗ
//!   xin **N frame liền nhau** rồi dùng cả cụm như một arena — `k5user`/`pshell`/`pci_caps`), chỉ
//!   **quay vòng** tái dùng bit đã thu hồi khi bump chạm trần — nhờ vậy hành vi cấp phát của ảnh
//!   **không đổi**;
//! - `free_frame` xoá bit bằng CAS; `frames_used()` = **số bit đang bật** (số frame **đang sống**,
//!   không phải con trỏ bump) nên frame đã thu hồi **không còn bị tính** và tái cấp phát được;
//! - PA **lệch trang**, **ngoài arena**, hoặc **double-free** trả [`FreeFrameError`] **có tên** và
//!   **không đổi** bitmap (fail-closed: frame đang sống không bao giờ bị cấp lần hai).
//!
//! Bitmap của đường sản phẩm là `static FREE_BITMAP: [AtomicU64; 2]` — **16 B** `.bss`, phủ đúng
//! [`BOOT_ARENA_FRAMES`] = 128 frame; hai handle của [`shared_boot_memory`] dùng **chung** bitmap
//! nên frame do handle nửa thấp cấp có thể được handle nửa cao thu hồi (và ngược lại).
//! [`BootMemory`] (nguồn của test host, không dùng trong ảnh) giữ bitmap **riêng cùng kích thước**
//! để hai test chạy song song không tranh bit của nhau.

// KT-457: tệp này chỉ dùng atomics + API an toàn — `forbid` để không ai lách bằng `unsafe`.
#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::mmu::TableMemory;

/// Số frame 4 KiB của arena bảng trang boot: **128** (512 KiB).
///
/// Đo được trên ảnh KT-249: identity map kernel + UART + GIC + trang probe dùng **8** frame
/// (gốc mức 0, mức 1, hai bảng mức 2, ba bảng mức 3, một bảng mức 3 cho trang probe) ⇒ 32 là
/// **4×** headroom cho bước sau (B3.4 physmap/nửa cao). Vượt thì `alloc_frame` trả `None` và boot
/// **PANIC** (fail-loud), không ghi ra ngoài arena.
///
/// **KT-273 nâng 32 → 44**: ảnh KT-269 đã dùng **hết 32** frame, PCI ECAM + cửa sổ BAR cần thêm
/// **10** frame; đo trên ảnh KT-273: `frames_used=37` ⇒ 44 frame còn **7** dự phòng.
///
/// **KT-338a nâng 44 → 64** — lý do: con số 44 bị **chặn bởi trần `.data+.bss`**, không phải bởi
/// nhu cầu thật (chính tài liệu cũ ghi "64 frame vẫn không dùng được vì `.bss` sẽ vượt trần").
/// Arena ra khỏi `.bss` ⇒ bỏ được chặn ấy. 64 frame = 44 (nhu cầu đã đo) + **4 trang DMA động**
/// (blk/net/gpu/input, KT-338a) + **16 frame** dự phòng cho các bảng trang của KT-338b (nối
/// `vifast-core` + IPC EL0) — vẫn là RAM **ngoài** ảnh nên **không** đụng trần I7.
///
/// **KT-339 nâng 64 → 96**: K5 nạp **ba ELF thật** (`procsrv`/`shell`/`echo`) vào VSpace — 10
/// frame segment + 2 stack + 1 ring + 4 Untyped rig + bảng trang mức 3 cho ba VA ảnh (đo được
/// ~22 frame). Trên ảnh 64 frame, đường PCI chết ngay sau TAP 20 với
/// `PANIC: arena boot hết frame cho trang DMA (KT-338a)` — bằng chứng đo, không phải ước lượng.
/// 96 = 64 + 32 frame (128 KiB RAM **ngoài** ảnh) để K5 + 4 trang DMA + dự phòng cùng sống.
///
/// **`KT-453`/`KT-449` nâng 96 → 128** — lý do **đo được**, không phải ước lượng: mốc 2c (hai tiến
/// trình EL0 + IPC) dùng 85 frame tính tới lúc nạp xong hai VSpace, rồi rig IPC xin thêm frame
/// Untyped cho 2 TCB + Endpoint + Reply + cnode ⇒ bộ đếm chạm trần và TAP 38 đỏ với dòng
/// `# umode: ipc setup fail stage=arena ok=0`. 128 = 96 + 32 frame (128 KiB RAM ngoài ảnh) đủ cho
/// rig IPC và còn dư cho mốc sau (thêm tiến trình, chương trình thứ ba).
///
/// **`KT-457`**: 128 frame = **đúng** sức chứa của bitmap [`BOOT_BITMAP_WORDS`] × 64 bit, và
/// `free_frame` đã là free-list thật (không còn no-op) nên frame thu hồi được tái cấp phát.
pub const BOOT_ARENA_FRAMES: usize = 128;

/// Số entry một frame bảng trang (512 × 8 B = 4 KiB).
pub const ENTRIES_PER_FRAME: usize = 512;

/// Số `u64` của arena.
pub const BOOT_ARENA_WORDS: usize = BOOT_ARENA_FRAMES * ENTRIES_PER_FRAME;

/// Số byte arena (bội của 4 KiB).
pub const BOOT_RAM_BYTES: usize = BOOT_ARENA_WORDS * 8;

/// Số **trang DMA động** cấp từ arena: một trang cho mỗi driver virtio một-hart
/// (`virtio-blk`, `virtio-net`, `virtio-gpu`, `virtio-input`).
///
/// Trước KT-338a bốn trang này là `static` 4 × 4 KiB trong `.bss` (`asm::DmaPage*`).
pub const BOOT_DMA_FRAMES: usize = 4;

/// Số từ 64 bit của **bitmap free-list**: 2 từ = 128 bit, phủ **đúng** [`BOOT_ARENA_FRAMES`].
///
/// Đây là toàn bộ trạng thái cấp phát động của arena sản phẩm — **16 B** `.bss` (không phải
/// `[bool; 128]` 128 B): một bit = một frame, bật = **đang sống**. Hai từ là đủ cho 128 frame nên
/// mỗi lần cấp/thu hồi chỉ cần **một** CAS trên **một** từ (không có khoá, không cấp phát).
pub const BOOT_BITMAP_WORDS: usize = 2;

/// Bất biến lúc biên dịch: bitmap 2 từ **phải** phủ hết arena (đổi một hằng mà quên hằng kia ⇒
/// lỗi biên dịch, không phải panic lúc boot).
const _: () = assert!(BOOT_ARENA_FRAMES <= BOOT_BITMAP_WORDS * 64);

/// Lỗi **có tên** của một lần `free_frame` không hợp lệ (KT-457) — trả về thay vì panic, và
/// **không đổi** bitmap (fail-closed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreeFrameError {
    /// PA không căn 4 KiB — không phải đáy một frame.
    Misaligned,
    /// PA ngoài `[base, base + frames × 4 KiB)` (hoặc arena chưa được công bố).
    OutOfRange,
    /// Bit đã là 0: frame **đang tự do** — thu hồi lần hai sẽ cấp trùng nếu vẫn xoá bit.
    DoubleFree,
}

impl FreeFrameError {
    /// Tên ổn định cho log/ca âm (không phụ thuộc `Debug`).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Misaligned => "Misaligned",
            Self::OutOfRange => "OutOfRange",
            Self::DoubleFree => "DoubleFree",
        }
    }
}

/// Bitmap free-list của **arena sản phẩm** (16 B `.bss`) — dùng chung cho mọi
/// [`SharedBootMemory`] và [`alloc_boot_frame`].
static FREE_BITMAP: [AtomicU64; BOOT_BITMAP_WORDS] =
    [const { AtomicU64::new(0) }; BOOT_BITMAP_WORDS];

/// `pa` → chỉ số frame trong `[base, base + frames × 4 KiB)`; lỗi **có tên** nếu lệch trang hoặc
/// ngoài dải.
fn frame_index(pa: u64, base: u64, frames: usize) -> Result<usize, FreeFrameError> {
    if pa & 0xFFF != 0 {
        return Err(FreeFrameError::Misaligned);
    }
    if pa < base {
        return Err(FreeFrameError::OutOfRange);
    }
    let frame = ((pa - base) / 0x1000) as usize;
    if frame >= frames {
        return Err(FreeFrameError::OutOfRange);
    }
    Ok(frame)
}

/// Con trỏ bump **chia sẻ** (KT-253, giữ nguyên từ trước KT-457) — **thứ tự cấp** frame của ảnh.
///
/// Vì sao vẫn cần dù đã có free-list: nhiều chỗ xin **N frame liền nhau** rồi dùng cả cụm như
/// **một** arena (`k5user` 4 frame, `pshell` 4 frame, `pci_caps` 4+1 frame). Free-list thuần
/// "cấp bit thấp nhất" sẽ trả một **lỗ hổng** nằm dưới con trỏ bump (do `unmap` thu hồi bảng
/// trang) xen giữa cụm ⇒ cụm **không liền** và `add_untyped(base, N×4 KiB)` ghi đè frame của
/// người khác. Vì vậy:
///
/// 1. cấp phát đi theo **bump** trước (đúng thứ tự của ảnh trước KT-457 — 0 đổi hành vi);
/// 2. chỉ khi bump **chạm trần** mới quay vòng và tái dùng các frame đã thu hồi (thấp nhất trước).
static SHARED_NEXT: AtomicUsize = AtomicUsize::new(0);

/// CAS **một** bit 0→1; `false` nếu bit đã bật (frame đang sống) hoặc CAS thua rồi thấy bit bật.
///
/// Lock-free: CAS `weak` thua thì đọc lại **chính** từ ấy và thử tiếp — không khoá, không cấp phát.
fn try_claim_bit(map: &[AtomicU64], frame: usize) -> bool {
    let word = &map[frame / 64];
    let mask = 1u64 << (frame % 64);
    let mut current = word.load(Ordering::Acquire);
    loop {
        if current & mask != 0 {
            return false;
        }
        match word.compare_exchange_weak(
            current,
            current | mask,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return true,
            Err(observed) => current = observed,
        }
    }
}

/// Quét bit tự do **thấp nhất** — chỉ dùng sau khi bump chạm trần (tái dùng frame đã thu hồi).
fn scan_free_frame(map: &[AtomicU64], frames: usize) -> Option<usize> {
    let mut frame = 0usize;
    while frame < frames {
        if try_claim_bit(map, frame) {
            return Some(frame);
        }
        frame += 1;
    }
    None
}

/// Cấp frame: **bump trước** (giữ thứ tự cấp của ảnh), quay vòng khi bump chạm trần.
///
/// `next` là con trỏ bump chia sẻ; bit tại `hint` phải tự do trước khi quay vòng (mọi frame dưới
/// trần chưa từng bị thu hồi theo thứ tự khác), nên đường bump **không** tái dùng lỗ hổng — đúng
/// điều kiện để các cụm N frame liền nhau vẫn liền.
fn claim_free_frame(map: &[AtomicU64], frames: usize, next: &AtomicUsize) -> Option<usize> {
    loop {
        let hint = next.load(Ordering::Acquire);
        if hint >= frames {
            break; // bump đã chạm trần ⇒ quay vòng
        }
        if try_claim_bit(map, hint) {
            // Chỉ tiến con trỏ khi vẫn ở đúng `hint` cũ; hai hart cùng cấp thì cả hai vẫn tiến,
            // chỉ có thể **lùi** hint chứ không cấp trùng frame (bit đã CAS).
            let _ = next.compare_exchange(hint, hint + 1, Ordering::AcqRel, Ordering::Acquire);
            return Some(hint);
        }
        // Ai đó đã lấy frame này (chỉ xảy ra sau khi quay vòng) ⇒ tiến hint rồi thử lại.
        let _ = next.compare_exchange(hint, hint + 1, Ordering::AcqRel, Ordering::Acquire);
    }
    scan_free_frame(map, frames)
}

/// Thu hồi frame: CAS bit 1→0. Bit đã 0 ⇒ [`FreeFrameError::DoubleFree`], **không** ghi gì.
fn release_frame(map: &[AtomicU64], frame: usize) -> Result<(), FreeFrameError> {
    let word = &map[frame / 64];
    let mask = 1u64 << (frame % 64);
    let mut current = word.load(Ordering::Acquire);
    loop {
        if current & mask == 0 {
            return Err(FreeFrameError::DoubleFree);
        }
        match word.compare_exchange_weak(
            current,
            current & !mask,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return Ok(()),
            Err(observed) => current = observed,
        }
    }
}

/// Số frame **đang sống** = số bit đang bật trong `frames` bit đầu của `map`.
///
/// `frames` không nhất thiết là bội của 64 (test dùng 32 frame), nên từ cuối được **mặt nạ** để
/// bit ngoài dải không bị đếm.
fn frames_in_use(map: &[AtomicU64], frames: usize) -> usize {
    let mut used = 0usize;
    let mut index = 0usize;
    while index < map.len() {
        let mut bits = map[index].load(Ordering::Acquire);
        if index == frames / 64 && !frames.is_multiple_of(64) {
            bits &= (1u64 << (frames % 64)) - 1;
        }
        used += bits.count_ones() as usize;
        index += 1;
    }
    used
}

/// PA 4 KiB của arena — công bố **một lần** ở `mmu_bringup` bằng [`publish_arena`].
///
/// `0` nghĩa là "chưa công bố"; [`alloc_boot_frame`] từ chối cấp trong trạng thái đó thay vì trả
/// địa chỉ rác.
static ARENA_BASE: AtomicU64 = AtomicU64::new(0);

/// Nguồn frame + bộ nhớ bảng trang trên một mảng `AtomicU64` căn trang.
///
/// `base` là **PA** của `words[0]`; trên đường boot PA == VA (identity) nên `base` cũng là địa
/// chỉ ảo của arena. `TableMemory` chỉ dùng `base` để quy đổi `pa → index`, **không** truy cập
/// bộ nhớ qua con trỏ thô.
pub struct BootMemory {
    words: &'static [AtomicU64],
    base: u64,
    frames: usize,
    /// Con trỏ bump **riêng** (giữ thứ tự cấp của `PageTable::new`/`map`).
    next: usize,
    /// Bitmap **riêng** của handle này (cùng cỡ bitmap sản phẩm): hai `BootMemory` dựng trên hai
    /// arena khác nhau (test host chạy song song) không tranh bit của nhau.
    free: [AtomicU64; BOOT_BITMAP_WORDS],
}

impl BootMemory {
    /// Dựng nguồn frame trên `words` (phải dài bội số của [`ENTRIES_PER_FRAME`]) ở PA `base`.
    ///
    /// `base` phải căn 4 KiB — arena tĩnh đã căn bằng `#[repr(align(4096))]`; test host dùng
    /// `FRAME_BASE` căn sẵn.
    pub fn new(words: &'static [AtomicU64], base: u64) -> Self {
        let frames = words.len() / ENTRIES_PER_FRAME;
        assert!(
            frames <= BOOT_BITMAP_WORDS * 64,
            "BootMemory: {frames} frame vượt sức chứa bitmap {} bit",
            BOOT_BITMAP_WORDS * 64
        );
        Self {
            words,
            base,
            frames,
            next: 0,
            free: [const { AtomicU64::new(0) }; BOOT_BITMAP_WORDS],
        }
    }

    /// PA của frame đầu tiên (địa chỉ arena) — để log bằng chứng.
    pub const fn base_hint(&self) -> u64 {
        self.base
    }

    /// Số frame **đang sống** (bằng chứng "tiêu bao nhiêu frame" cho log boot) — đọc từ bitmap
    /// nên frame đã `free_frame` **không** còn bị tính.
    pub fn frames_used(&self) -> usize {
        frames_in_use(&self.free, self.frames)
    }

    /// Tổng số frame của arena.
    pub const fn frames_total(&self) -> usize {
        self.frames
    }

    /// PA của frame thứ `frame` (không kiểm biên — dùng nội bộ sau khi đã kiểm).
    const fn frame_pa(&self, frame: usize) -> u64 {
        self.base + (frame as u64) * 4096
    }

    /// Thu hồi frame **có kiểm** (KT-457): trả lỗi **có tên** thay vì panic, bitmap không đổi khi
    /// lỗi. `TableMemory::free_frame` (hợp đồng cũ, không có kênh lỗi) gọi hàm này và **nuốt**
    /// lỗi — nhưng vì lỗi không đổi bitmap nên hành vi vẫn fail-closed.
    pub fn try_free_frame(&self, pa: u64) -> Result<(), FreeFrameError> {
        let frame = frame_index(pa, self.base, self.frames)?;
        release_frame(&self.free, frame)
    }

    /// `pa` → chỉ số từ đầu arena; `None` nếu ngoài arena hoặc không căn 4 KiB.
    fn word_index(&self, pa: u64, index: usize) -> Option<usize> {
        if index >= ENTRIES_PER_FRAME || pa & 0xFFF != 0 || pa < self.base {
            return None;
        }
        let offset = pa - self.base;
        let frame = (offset / 4096) as usize;
        if frame >= self.frames {
            return None;
        }
        Some(frame * ENTRIES_PER_FRAME + index)
    }
}

impl TableMemory for BootMemory {
    fn alloc_frame(&mut self) -> Option<u64> {
        // Bump trước (thứ tự cấp của ảnh); quay vòng sau khi chạm trần.
        let frame = if self.next < self.frames && try_claim_bit(&self.free, self.next) {
            let frame = self.next;
            self.next += 1;
            frame
        } else {
            let frame = scan_free_frame(&self.free, self.frames)?;
            if frame >= self.next {
                self.next = frame + 1;
            }
            frame
        };
        Some(self.frame_pa(frame))
    }

    /// Free-list thật (KT-457) — frame về nguồn ngay; lỗi **không** panic ở hợp đồng cũ.
    fn free_frame(&mut self, pa: u64) {
        let _ = self.try_free_frame(pa);
    }

    fn read_entry(&self, pa: u64, index: usize) -> Option<u64> {
        self.word_index(pa, index)
            .map(|i| self.words[i].load(Ordering::Relaxed))
    }

    fn write_entry(&mut self, pa: u64, index: usize, entry: u64) -> bool {
        match self.word_index(pa, index) {
            Some(i) => {
                self.words[i].store(entry, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    fn zero_frame(&mut self, pa: u64) -> bool {
        for index in 0..ENTRIES_PER_FRAME {
            if !self.write_entry(pa, index, 0) {
                return false;
            }
        }
        true
    }
}

/// Công bố **PA** của arena (KT-338a) — gọi **một lần** trong `mmu_bringup`, trước
/// [`shared_boot_memory`] đầu tiên.
///
/// `base` phải căn 4 KiB và là đầu vùng [`BOOT_RAM_BYTES`] byte RAM **ngoài ảnh** mà `mmu_bringup`
/// sẽ map **identity** (`VA == PA`) vào cả bảng boot lẫn `VSpace`. Arena **không** còn là `static`
/// trong `.bss` — vị trí do linker (`__kernel_end`) quyết định lúc chạy.
pub fn publish_arena(base: u64) {
    ARENA_BASE.store(base, Ordering::Release);
}

/// PA arena đã công bố; `0` ⇔ chưa công bố.
pub fn arena_base() -> u64 {
    ARENA_BASE.load(Ordering::Acquire)
}

/// Số byte vùng RAM boot (arena + mọi thứ cấp từ nó) — bội của 4 KiB.
pub const fn boot_ram_bytes() -> usize {
    BOOT_RAM_BYTES
}

/// Cấp **một** frame 4 KiB từ arena cho **vùng DMA động** (KT-338a) — `None` khi chưa công bố
/// arena hoặc đã cạn.
///
/// Đây là đường cấp phát có thể chạy **sau** khi các hart phụ đã online (driver virtio chạy ở
/// `el0_done`), nên từ KT-457 nó dùng **cùng** bitmap CAS với [`SharedBootMemory`] thay vì con
/// trỏ bump `fetch_add`: hai đường cấp (bảng trang + DMA) không thể trùng frame, và frame đã thu
/// hồi được cấp lại.
///
/// Caller **phải** zero frame trước khi dùng (`asm::dma_page_*` làm việc đó) — vùng RAM sau ảnh
/// không được `_start` zero hộ.
pub fn alloc_boot_frame() -> Option<u64> {
    let base = arena_base();
    if base == 0 {
        return None;
    }
    // **KT-457** — cấp từ **cùng** free-list bitmap với [`SharedBootMemory`] (một arena, một
    // nguồn sự thật). Trước KT-457 đây là `fetch_add` trên con trỏ bump; nay là CAS trên bit nên
    // frame đã thu hồi được **tái cấp phát**, và hai đường cấp không thể trùng frame.
    let frame = claim_free_frame(&FREE_BITMAP, BOOT_ARENA_FRAMES, &SHARED_NEXT)?;
    Some(base + (frame as u64) * 0x1000)
}

/// Thu hồi **một** frame đã cấp bởi [`alloc_boot_frame`] (KT-457) — đối xứng của hàm trên.
///
/// Lỗi **có tên** ([`FreeFrameError`]) và **không đổi** bitmap: PA ngoài arena/lệch trang, hoặc
/// frame đã tự do (double-free). Đây là cửa để test host và đường giải phóng của rig kiểm
/// `alloc == free`; ảnh sản phẩm đi qua `PageTable::destroy`/`TableMemory::free_frame`.
pub fn free_boot_frame(pa: u64) -> Result<(), FreeFrameError> {
    let base = arena_base();
    if base == 0 {
        return Err(FreeFrameError::OutOfRange);
    }
    let frame = frame_index(pa, base, BOOT_ARENA_FRAMES)?;
    release_frame(&FREE_BITMAP, frame)
}

// =====================================================================================
// KT-253 (B3.4) — arena **chia sẻ** cho hai bảng trang (nửa thấp + nửa cao)
// =====================================================================================

/// Nguồn frame **chia sẻ**: hai handle cùng trỏ một arena + **một** bitmap free-list.
///
/// Khác [`BootMemory`] ở đúng một điểm: bitmap là `&'static [AtomicU64; BOOT_BITMAP_WORDS]` được
/// chia sẻ (đường sản phẩm: `FREE_BITMAP`) thay vì mảng riêng trong handle. Nhờ vậy frame do
/// bảng nửa thấp cấp có thể được bảng nửa cao thu hồi (và ngược lại) mà **không** cần khoá, không
/// cần `unsafe`; mọi thứ còn lại — `TableMemory`, kiểm biên — giữ nguyên ngữ nghĩa.
pub struct SharedBootMemory {
    words: &'static [AtomicU64],
    base: u64,
    frames: usize,
    /// Con trỏ bump **chia sẻ** với handle còn lại và với [`alloc_boot_frame`]
    /// ([`SHARED_NEXT`]) — xem lý do ở [`claim_free_frame`].
    next: &'static AtomicUsize,
    free: &'static [AtomicU64; BOOT_BITMAP_WORDS],
}

impl SharedBootMemory {
    /// Dựng handle trên `words` (bội số của [`ENTRIES_PER_FRAME`]) ở PA `base`, dùng chung
    /// `free` với handle còn lại (đường sản phẩm: [`FREE_BITMAP`]).
    pub fn new(
        words: &'static [AtomicU64],
        base: u64,
        next: &'static AtomicUsize,
        free: &'static [AtomicU64; BOOT_BITMAP_WORDS],
    ) -> Self {
        let frames = words.len() / ENTRIES_PER_FRAME;
        assert!(
            frames <= BOOT_BITMAP_WORDS * 64,
            "SharedBootMemory: {frames} frame vượt sức chứa bitmap {} bit",
            BOOT_BITMAP_WORDS * 64
        );
        Self {
            words,
            base,
            frames,
            next,
            free,
        }
    }

    /// PA của frame đầu tiên (địa chỉ arena) — để log bằng chứng.
    pub const fn base_hint(&self) -> u64 {
        self.base
    }

    /// Số frame **đang sống** trên toàn arena (cả hai bảng) — bằng chứng "tiêu bao nhiêu frame".
    pub fn frames_used(&self) -> usize {
        frames_in_use(self.free, self.frames)
    }

    /// Tổng số frame của arena.
    pub const fn frames_total(&self) -> usize {
        self.frames
    }

    /// Thu hồi frame **có kiểm** (KT-457) — lỗi **có tên**, bitmap không đổi khi lỗi. Hợp đồng
    /// `TableMemory::free_frame` (không có kênh lỗi) gọi hàm này và nuốt lỗi, nhưng vì lỗi
    /// không đổi bitmap nên vẫn fail-closed.
    pub fn try_free_frame(&self, pa: u64) -> Result<(), FreeFrameError> {
        let frame = frame_index(pa, self.base, self.frames)?;
        release_frame(self.free, frame)
    }

    /// `pa` → chỉ số từ đầu arena; `None` nếu ngoài arena hoặc không căn 4 KiB.
    fn word_index(&self, pa: u64, index: usize) -> Option<usize> {
        if index >= ENTRIES_PER_FRAME || pa & 0xFFF != 0 || pa < self.base {
            return None;
        }
        let frame = ((pa - self.base) / 4096) as usize;
        if frame >= self.frames {
            return None;
        }
        Some(frame * ENTRIES_PER_FRAME + index)
    }
}

impl TableMemory for SharedBootMemory {
    fn alloc_frame(&mut self) -> Option<u64> {
        let frame = claim_free_frame(self.free, self.frames, self.next)?;
        Some(self.base + (frame as u64) * 4096)
    }

    /// Free-list thật (KT-457) — frame về nguồn ngay; lỗi **không** panic ở hợp đồng cũ.
    fn free_frame(&mut self, pa: u64) {
        let _ = self.try_free_frame(pa);
    }

    fn read_entry(&self, pa: u64, index: usize) -> Option<u64> {
        self.word_index(pa, index)
            .map(|i| self.words[i].load(Ordering::Relaxed))
    }

    fn write_entry(&mut self, pa: u64, index: usize, entry: u64) -> bool {
        match self.word_index(pa, index) {
            Some(i) => {
                self.words[i].store(entry, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    fn zero_frame(&mut self, pa: u64) -> bool {
        for index in 0..ENTRIES_PER_FRAME {
            if !self.write_entry(pa, index, 0) {
                return false;
            }
        }
        true
    }
}

/// Hai handle **chia sẻ** arena của ảnh: `(nửa thấp, nửa cao)` — KT-253.
///
/// **KT-338a**: arena nằm ngoài ảnh, PA do [`publish_arena`] công bố; `words` là lát
/// [`crate::asm::arena_words`] trên **VA identity** của arena (`VA == PA`). Nhờ identity, cùng
/// một lát ấy dùng được **trước** khi bật MMU (PA), **sau** khi nhảy nửa cao (TTBR0 vẫn map VA
/// thấp) và **sau** `VSpace::activate` (`VSpace` map identity vùng RAM boot) — không cần alias
/// nửa cao riêng cho arena.
///
/// **KT-457**: hai handle dùng chung [`FREE_BITMAP`] nên cấp/thu hồi frame **xuyên handle** đúng.
/// Gọi **một lần** trong `kmain`; gọi lần hai vẫn an toàn (cùng bitmap, cùng arena) và **không**
/// còn "cấp tiếp từ chỗ cũ" kiểu bump — bit nào đang sống thì không bị cấp lại.
pub fn shared_boot_memory() -> (SharedBootMemory, SharedBootMemory) {
    let base = arena_base();
    shared_boot_memory_at(crate::asm::arena_words(base), base)
}

/// Như [`shared_boot_memory`] nhưng **chỉ định** lát `words` và PA arena.
///
/// Tách ra để test host dựng arena trên `Vec`/`Box` (không cần RAM thật) và để ảnh truyền **cùng**
/// PA đã công bố. `words.len()` phải là bội của [`ENTRIES_PER_FRAME`] và không vượt sức chứa
/// bitmap (128 frame).
pub fn shared_boot_memory_at(
    words: &'static [AtomicU64],
    base: u64,
) -> (SharedBootMemory, SharedBootMemory) {
    let low = SharedBootMemory::new(words, base, &SHARED_NEXT, &FREE_BITMAP);
    let high = SharedBootMemory::new(words, base, &SHARED_NEXT, &FREE_BITMAP);
    (low, high)
}
