// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-457** — ca kiểm **free-list thật** của arena bảng trang aarch64.
//!
//! ```text
//! cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-plat-aarch64 --test bootmem_free
//! ```
//!
//! Trước KT-457 `BootMemory::free_frame`/`SharedBootMemory::free_frame` là **no-op**: frame bị
//! `PageTable::unmap`/`destroy` thu hồi **không** về nguồn, và `frames_used()` là con trỏ bump
//! chỉ tăng. Các ca dưới đo **hành vi**, không đo lời khai:
//!
//! - **double-free** và **out-of-range/misaligned** trả [`FreeFrameError`] **có tên**, bitmap
//!   **không đổi** (fail-closed ⇒ frame đang sống không thể bị cấp lần hai);
//! - frame đã thu hồi được **tái cấp phát** ngay (thấp nhất trước), nên `frames_used()` trở về
//!   đúng mốc cũ sau mỗi vòng `alloc → free` — đây là "chạy lặp 3 lần không giảm `frames_left`";
//! - `PageTable::destroy` trả **toàn bộ** cây bảng trang (kể cả gốc) về nguồn: 3 vòng
//!   `new → map → destroy` liên tiếp vẫn bắt đầu lại từ **0** frame đang sống;
//! - hai handle `shared_boot_memory_at` dùng **chung** bitmap nên frame do handle nửa thấp cấp
//!   được handle nửa cao thu hồi (và ngược lại) — đúng arena chia sẻ của ảnh.
//!
//! Tất cả ca dùng nguồn frame host (`Box::leak`) — không QEMU, không `unsafe`.

use core::sync::atomic::AtomicU64;

use vifast_plat_aarch64::bootmem::{
    alloc_boot_frame, arena_base, free_boot_frame, publish_arena, shared_boot_memory_at,
    BootMemory, FreeFrameError, BOOT_ARENA_FRAMES, ENTRIES_PER_FRAME,
};
use vifast_plat_aarch64::format::{Aarch64, Perms};
use vifast_plat_aarch64::mmu::{PageTable, TableMemory};

/// PA gốc của arena host (4 KiB aligned) — khác `FRAME_BASE` của `mmu_boot.rs` để log dễ đọc.
const FRAME_BASE: u64 = 0x5000_0000;

/// Arena host `'static` đúng cỡ arena sản phẩm (128 frame × 4 KiB = 512 KiB).
fn arena() -> &'static [AtomicU64] {
    Box::leak(
        (0..BOOT_ARENA_FRAMES * ENTRIES_PER_FRAME)
            .map(|_| AtomicU64::new(0))
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    )
}

/// **Ca âm #1 — double-free có tên.** `free_frame` (hợp đồng cũ) và `try_free_frame` (kiểm) đều
/// phải hành xử fail-closed: lần hai trả `DoubleFree`, **không** xoá bit lần nữa.
#[test]
fn double_free_is_named_and_keeps_bitmap() {
    let mut mem = BootMemory::new(arena(), FRAME_BASE);
    let pa = mem.alloc_frame().expect("cấp frame");
    assert_eq!(mem.frames_used(), 1);

    mem.free_frame(pa); // hợp đồng `TableMemory` (không kênh lỗi)
    assert_eq!(mem.frames_used(), 0, "frame về nguồn ngay");

    assert_eq!(
        mem.try_free_frame(pa),
        Err(FreeFrameError::DoubleFree),
        "double-free phải là lỗi có tên"
    );
    assert_eq!(mem.try_free_frame(pa).unwrap_err().name(), "DoubleFree");
    assert_eq!(mem.frames_used(), 0, "lỗi không được bật lại bit");
}

/// **Ca âm #2 — out-of-range/misaligned có tên.** PA ngoài arena, PA dưới `base`, PA lệch trang
/// đều trả lỗi; bitmap không đổi.
#[test]
fn out_of_range_and_misaligned_are_named() {
    let mut mem = BootMemory::new(arena(), FRAME_BASE);
    let pa = mem.alloc_frame().expect("cấp frame");
    assert_eq!(
        mem.try_free_frame(FRAME_BASE + (BOOT_ARENA_FRAMES as u64) * 0x1000),
        Err(FreeFrameError::OutOfRange),
        "PA ngay sau frame cuối"
    );
    assert_eq!(
        mem.try_free_frame(FRAME_BASE - 0x1000),
        Err(FreeFrameError::OutOfRange),
        "PA dưới đáy arena"
    );
    assert_eq!(
        mem.try_free_frame(pa + 1),
        Err(FreeFrameError::Misaligned),
        "PA lệch trang"
    );
    assert_eq!(
        mem.try_free_frame(0xDEAD_0000),
        Err(FreeFrameError::OutOfRange)
    );
    assert_eq!(mem.frames_used(), 1, "các lần lỗi không đổi bitmap");
    assert_eq!(mem.try_free_frame(pa), Ok(()));
    assert_eq!(mem.frames_used(), 0);
}

/// **Thứ tự bump + tái cấp phát 3 vòng.** Đường cấp phát của ảnh phải giữ **đúng thứ tự** cũ
/// (nhiều chỗ xin N frame liền nhau rồi dùng cả cụm như một arena — `k5user`/`pshell`/`pci_caps`);
/// free-list chỉ quay vòng **sau khi** bump chạm trần, khi đó frame vừa trả được cấp lại ngay.
#[test]
fn bump_order_then_reallocation_three_cycles() {
    let mut mem = BootMemory::new(arena(), FRAME_BASE);

    // 1) Cấp đủ 128 frame: **liên tiếp** từ `base` (hợp đồng bump của ảnh trước KT-457).
    let mut held = [0u64; BOOT_ARENA_FRAMES];
    for (slot, item) in held.iter_mut().enumerate() {
        *item = mem.alloc_frame().expect("cấp hết arena");
        assert_eq!(
            *item,
            FRAME_BASE + (slot as u64) * 0x1000,
            "frame {slot} phải liền kề — cụm N frame của ảnh sống nhờ bất biến này"
        );
    }
    assert_eq!(mem.alloc_frame(), None, "cạn arena ⇒ None");
    assert_eq!(mem.frames_used(), BOOT_ARENA_FRAMES);

    // 2) Ba vòng `free → alloc`: trả frame cuối rồi cấp lại **đúng** frame ấy (quay vòng, thấp
    //    nhất trước). `frames_used` không rò rỉ ⇒ `frames_left` không giảm qua 3 vòng.
    for cycle in 0..3 {
        let last = held[BOOT_ARENA_FRAMES - 1];
        mem.free_frame(last);
        assert_eq!(
            mem.frames_used(),
            BOOT_ARENA_FRAMES - 1,
            "vòng {cycle}: số frame đang sống phải giảm ngay"
        );
        assert_eq!(
            mem.alloc_frame(),
            Some(last),
            "vòng {cycle}: frame vừa thu hồi phải cấp lại được"
        );
        assert_eq!(
            mem.frames_used(),
            BOOT_ARENA_FRAMES,
            "vòng {cycle}: không rò rỉ sau khi cấp lại"
        );
    }

    // 3) Fail-closed vẫn đúng sau khi đã quay vòng; frame tự do thấp nhất được cấp lại.
    mem.free_frame(held[0]);
    assert_eq!(mem.try_free_frame(held[0]), Err(FreeFrameError::DoubleFree));
    assert_eq!(
        mem.try_free_frame(FRAME_BASE + (BOOT_ARENA_FRAMES as u64) * 0x1000),
        Err(FreeFrameError::OutOfRange)
    );
    assert_eq!(
        mem.try_free_frame(held[0] + 1),
        Err(FreeFrameError::Misaligned)
    );
    assert_eq!(mem.alloc_frame(), Some(held[0]), "frame tự do thấp nhất");
}

/// **`PageTable::destroy` trả toàn bộ cây** — 3 vòng `new → map → destroy` vẫn bắt đầu từ 0.
///
/// Đây là đường mà `VSpace::destroy`/`unmap` dùng để thu hồi bảng trang; nếu `free_frame` còn
/// no-op thì `frames_used` sẽ phình sau mỗi vòng (nợ KT-453).
#[test]
fn page_table_destroy_returns_every_frame_three_times() {
    let mut mem = BootMemory::new(arena(), FRAME_BASE);
    for cycle in 0..3 {
        assert_eq!(mem.frames_used(), 0, "vòng {cycle}: bắt đầu từ 0");
        let mut table = PageTable::<Aarch64, _>::new(mem).expect("gốc");
        for page in 0..4u64 {
            table
                .map(
                    0x6000_0000 + page * 0x1000,
                    FRAME_BASE + 0x20_0000 + page * 0x1000,
                    Perms::KERNEL_RW,
                )
                .expect("map");
        }
        assert!(table.memory().frames_used() > 1, "có bảng trung gian thật");
        mem = table.destroy().expect("destroy");
        assert_eq!(mem.frames_used(), 0, "vòng {cycle}: destroy trả hết");
    }
}

/// **Arena chia sẻ + cửa global.** Hai handle cùng bitmap + cùng con trỏ bump, nên frame cấp bởi
/// handle nửa thấp được handle nửa cao thu hồi; [`alloc_boot_frame`]/[`free_boot_frame`] dùng
/// **cùng** bitmap (một nguồn sự thật), và double-free/out-of-range qua cửa global cũng có tên.
///
/// Một `#[test]` duy nhất cho trạng thái `static` toàn cục — các ca dùng [`BootMemory`] ở trên
/// có bitmap + bump riêng nên chạy song song không tranh bit.
#[test]
fn shared_handles_and_global_calls_share_one_bitmap() {
    let base = FRAME_BASE;
    publish_arena(base);
    assert_eq!(arena_base(), base);

    // Cấp qua cửa global (DMA) — frame 0 theo bump.
    let dma = alloc_boot_frame().expect("frame DMA");
    assert_eq!(dma, base, "bump bắt đầu ở frame 0");

    // Hai handle của cùng arena: cấp xuyên handle, thu hồi xuyên handle.
    let (mut low, mut high) = shared_boot_memory_at(arena(), base);
    let a = low.alloc_frame().expect("low cấp");
    let b = high.alloc_frame().expect("high cấp");
    assert_eq!((a, b), (base + 0x1000, base + 0x2000), "bump liên tục");
    assert_eq!(low.frames_used(), 3, "dma + a + b");

    // Frame `c` cấp bởi `low`, thu hồi bởi `high` (chung bitmap) — double-free bị bắt.
    let c = high.alloc_frame().expect("high cấp c");
    assert_eq!(c, base + 0x3000);
    assert_eq!(low.try_free_frame(c), Ok(()), "handle kia thu hồi được");
    assert_eq!(
        low.try_free_frame(c),
        Err(FreeFrameError::DoubleFree),
        "double-free xuyên handle vẫn bị bắt"
    );
    assert_eq!(low.frames_used(), 3, "dma + a + b");

    // Cấp hết phần còn lại ⇒ bump chạm trần rồi quay vòng: frame `c` (lỗ hổng duy nhất) được cấp
    // lại **cuối cùng**, chứng minh thứ tự bump trước, tái dùng sau.
    let mut rest = [0u64; BOOT_ARENA_FRAMES];
    let mut n = 0usize;
    while n < BOOT_ARENA_FRAMES {
        match high.alloc_frame() {
            Some(pa) => {
                rest[n] = pa;
                n += 1;
            }
            None => break,
        }
    }
    assert_eq!(n, BOOT_ARENA_FRAMES - 3, "cấp hết phần còn lại (c đã trả)");
    assert_eq!(
        rest[n - 1],
        c,
        "frame đã thu hồi được cấp lại sau khi chạm trần"
    );
    assert_eq!(low.frames_used(), BOOT_ARENA_FRAMES);

    // Cửa global thu hồi được frame do handle cấp (một bitmap) và cấp lại đúng frame ấy.
    assert_eq!(free_boot_frame(c), Ok(()));
    assert_eq!(
        low.alloc_frame(),
        Some(c),
        "frame tự do thấp nhất được cấp lại"
    );
    assert_eq!(free_boot_frame(dma), Ok(()));
    assert_eq!(
        low.alloc_frame(),
        Some(dma),
        "frame global thấp nhất được cấp lại"
    );
    assert_eq!(free_boot_frame(dma), Ok(()), "trả lại lần hai hợp lệ");
    assert_eq!(free_boot_frame(dma), Err(FreeFrameError::DoubleFree));
    assert_eq!(
        free_boot_frame(base + (BOOT_ARENA_FRAMES as u64) * 0x1000),
        Err(FreeFrameError::OutOfRange)
    );
    assert_eq!(free_boot_frame(dma + 1), Err(FreeFrameError::Misaligned));
    assert_eq!(
        low.alloc_frame(),
        Some(dma),
        "cấp lại để dọn (mọi frame còn sống đều thu hồi được)"
    );

    // Dọn sạch: mọi frame còn sống đều thu hồi được ⇒ 0.
    low.free_frame(a);
    high.free_frame(b);
    low.free_frame(c);
    low.free_frame(dma);
    for pa in rest.iter().take(n - 1) {
        low.free_frame(*pa);
    }
    assert_eq!(low.frames_used(), 0);
}
