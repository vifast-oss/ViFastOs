// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-460`** (`D2-318`) — phần **tái dùng frame** của mốc 2c: parse ELF, thu frame của
//! shell/procsrv **đã chết**, copy ELF vào đó rồi ghi lá bảng trang (walk 4 cấp thật, cùng bộ bit
//! `X86_64::encode_leaf` với `PageTable::map`).
//!
//! Tách khỏi [`crate::ipc2c`] để tệp pha chính ≤ 1.500 dòng (**R1**, KT-331); phần này là cơ chế
//! bộ nhớ thuần, không quyết định luồng IPC/scheduler.

use core::fmt::Write;
use core::sync::atomic::{AtomicU64, Ordering};

use vifast_plat_x86_64::asm;
use vifast_plat_x86_64::bootmem::BootArena;
use vifast_plat_x86_64::format::{MemAttr, Perms, Shareability, X86_64};
use vifast_plat_x86_64::userload;
use vifast_plat_x86_64::vspace::VSpace;

use crate::ipc2c::{
    BUF_PA, CANARY, CANARY_PA, CLIENT, CLIENT_ELF, CROSS_VA, ELF_BASE, ELF_END, ELF_PAGES,
    EM_X86_64, IPC_VA, LOAD_PA_A, LOAD_PA_B, PROCS, PROC_NAMES, ROOT, SERVER, SERVER_ELF,
    STACK_TOP,
};
use crate::Console;

/// Số trang ELF cũ tối đa mỗi bên có thể **tái dùng** (shell 3 + procsrv 4 ⇒ 8 là trần an toàn).
const MAX_OLD_PAGES: usize = 8;
/// VA của các trang ELF cũ của pha shell (đã chết) — nguồn frame **không** cấp mới từ arena.
static OLD_VA: [[AtomicU64; MAX_OLD_PAGES]; PROCS] =
    [const { [const { AtomicU64::new(0) }; MAX_OLD_PAGES] }; PROCS];
/// PA của các trang ấy (đo bằng `VSpace::translate` lúc nạp) — frame được **tái dùng**.
static OLD_PA: [[AtomicU64; MAX_OLD_PAGES]; PROCS] =
    [const { [const { AtomicU64::new(0) }; MAX_OLD_PAGES] }; PROCS];
/// Số trang ELF cũ đã ghi.
static OLD_N: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Dải VA của ELF cũ (để in bằng chứng "frame lấy từ đâu").
static OLD_BASE: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
static OLD_END: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];

/// Zero một frame 4 KiB ở PA identity (arena NOLOAD **không** được `.bss` zero hộ).
pub(crate) fn zero_page(pa: u64) {
    let mut offset = 0u64;
    while offset < 0x1000 {
        asm::write_u64(pa + offset, 0);
        offset += 8;
    }
}

/// **Hình dạng** một ELF sau khi **chỉ parse** (không cấp frame): đủ để copy vào frame tái dùng.
pub(crate) struct ElfShape {
    pub entry: u64,
    pub base: u64,
    pub end: u64,
    pub pages: usize,
    pub segments: usize,
}

/// Parse `bytes` và tính `base/end/pages` **đúng như** `userload::load_elf` (nhưng **không** cấp
/// frame, **không** đăng ký dải). Trả `None` ⇔ ELF hỏng/không có `PT_LOAD` (fail-closed).
pub(crate) fn elf_shape(bytes: &[u8]) -> Option<ElfShape> {
    let image = vifast_elf::parse(
        bytes,
        EM_X86_64,
        userload::USER_WINDOW_BASE,
        userload::USER_WINDOW_END,
    )
    .ok()?;
    let mut pages = 0usize;
    let mut base = u64::MAX;
    let mut end = 0u64;
    for segment in image.segments() {
        let seg_start = segment.vaddr & !(0x1000 - 1);
        let seg_end = segment.memory_end()?;
        if seg_start < base {
            base = seg_start;
        }
        if seg_end > end {
            end = seg_end;
        }
        pages += ((seg_end.saturating_sub(seg_start)) / 0x1000) as usize;
    }
    if pages == 0 || base == u64::MAX || end <= base {
        return None;
    }
    Some(ElfShape {
        entry: image.entry,
        base,
        end,
        pages,
        segments: image.segment_count(),
    })
}

/// Ghi VA/PA các trang `[base, end)` của ELF **cũ** trong `vs`; trả số trang đã ghi (≤
/// [`MAX_OLD_PAGES`], dừng an toàn nếu tràn — caller coi là thiếu frame).
pub(crate) fn collect_old(vs: &VSpace<BootArena>, proc: usize, base: u64, end: u64) -> usize {
    OLD_BASE[proc].store(base, Ordering::Release);
    OLD_END[proc].store(end, Ordering::Release);
    let mut count = 0usize;
    let mut va = base & !0xFFF;
    while va < end && count < MAX_OLD_PAGES {
        match vs.translate(va) {
            Ok(t) => {
                OLD_VA[proc][count].store(va, Ordering::Release);
                OLD_PA[proc][count].store(t.pa & !0xFFF, Ordering::Release);
                count += 1;
            }
            Err(_) => break,
        }
        va += 0x1000;
    }
    OLD_N[proc].store(count as u64, Ordering::Release);
    count
}

/// PA của ô lá phủ `va` trong cây `root` (walk 4 cấp thật, **không** cấp phát): `Some(địa chỉ ô)`
/// ⇔ cả ba bảng trung gian đều **present** và **không** phải block (`PS = 0`).
fn leaf_entry_pa(root: u64, va: u64) -> Option<u64> {
    let mut table = root & !0xFFF;
    let mut level = 0usize;
    while level < 3 {
        let index = X86_64::index(va, level) as u64;
        let entry = asm::read_u64(table + index * 8);
        if entry & 1 == 0 || entry & (1 << 7) != 0 {
            return None;
        }
        table = entry & 0x000F_FFFF_FFFF_F000;
        level += 1;
    }
    Some(table + (X86_64::index(va, 3) as u64) * 8)
}

/// PA của lá phủ `va` (`None` ⇔ chưa map) — đọc lại sau khi ghi, **không** tin biến nội bộ.
fn pa_of(root: u64, va: u64) -> Option<u64> {
    let entry_pa = leaf_entry_pa(root, va)?;
    let entry = asm::read_u64(entry_pa);
    if entry & 1 == 0 {
        return None;
    }
    Some(entry & 0x000F_FFFF_FFFF_F000)
}

/// Ghi **một** lá bảng trang `va → pa` với `perms` (dùng `X86_64::encode_leaf` của crate arch —
/// cùng bộ bit với `PageTable::map`, kể cả `A/D = 1` eager và `NX = !exec`).
fn map_leaf(root: u64, va: u64, pa: u64, perms: Perms) -> bool {
    let Some(entry_pa) = leaf_entry_pa(root, va) else {
        return false;
    };
    asm::write_u64(
        entry_pa,
        X86_64::encode_leaf(pa, perms, MemAttr::Normal, Shareability::Inner),
    );
    true
}

/// Xoá lá bảng trang của `va` (trả trang cũ về trạng thái **không map** — frame vẫn còn).
fn clear_leaf(root: u64, va: u64) -> bool {
    let Some(entry_pa) = leaf_entry_pa(root, va) else {
        return false;
    };
    asm::write_u64(entry_pa, 0);
    true
}

/// Quyền của segment theo `W^X` — **cùng** quy tắc `userload::perms_for` (không bao giờ `W|X`).
const fn perms_for(exec: bool, write: bool) -> Perms {
    if exec {
        Perms::USER_RX
    } else if write {
        Perms::USER_RW
    } else {
        Perms::USER_RO
    }
}

/// Copy một ELF vào **các frame tái dùng** của `proc` và map tại **đúng VA liên kết**
/// (`0x7010_0000`): zero trang, copy `filesz`, xoá lá cũ, ghi lá mới. `false` ⇔ thiếu frame/ELF
/// hỏng/bảng trang thiếu (đã in lỗi **có tên**, không PANIC).
fn place_elf(proc: usize, bytes: &[u8], console: &mut Console) -> bool {
    let Ok(image) = vifast_elf::parse(
        bytes,
        EM_X86_64,
        userload::USER_WINDOW_BASE,
        userload::USER_WINDOW_END,
    ) else {
        let _ = writeln!(
            console,
            "# ipc2c: place ok=0 proc={} err=BadElf",
            PROC_NAMES[proc]
        );
        return false;
    };
    let root = ROOT[proc].load(Ordering::Acquire);
    let mut cursor = 0usize;
    for segment in image.segments() {
        let seg_start = segment.vaddr & !0xFFF;
        let Some(seg_end) = segment.memory_end() else {
            let _ = writeln!(
                console,
                "# ipc2c: place ok=0 proc={} err=NoFrame",
                PROC_NAMES[proc]
            );
            return false;
        };
        let file_start = segment.vaddr;
        let file_end = segment.vaddr.saturating_add(segment.file_size as u64);
        let perms = perms_for(segment.executable(), segment.writable());
        let mut va = seg_start;
        while va < seg_end {
            if cursor >= OLD_N[proc].load(Ordering::Acquire) as usize {
                let _ = writeln!(
                    console,
                    "# ipc2c: place ok=0 proc={} err=NoReuseFrame va=0x{va:x}",
                    PROC_NAMES[proc]
                );
                return false;
            }
            let pa = OLD_PA[proc][cursor].load(Ordering::Acquire);
            let old_va = OLD_VA[proc][cursor].load(Ordering::Acquire);
            cursor += 1;
            zero_page(pa);
            let copy_start = va.max(file_start);
            let copy_end = (va + 0x1000).min(file_end);
            let mut offset = 0u64;
            while copy_start + offset < copy_end {
                let file_index = segment.file_offset as u64 + (copy_start - file_start) + offset;
                let Some(byte) = bytes.get(file_index as usize) else {
                    let _ = writeln!(
                        console,
                        "# ipc2c: place ok=0 proc={} err=FileRange",
                        PROC_NAMES[proc]
                    );
                    return false;
                };
                asm::write_u8(pa + (copy_start - va) + offset, *byte);
                offset += 1;
            }
            // Bỏ mapping **cũ** của chương trình đã chết, rồi map cùng frame ở VA mới.
            if old_va != 0 && !clear_leaf(root, old_va) {
                let _ = writeln!(
                    console,
                    "# ipc2c: place ok=0 proc={} err=ClearOld va=0x{old_va:x}",
                    PROC_NAMES[proc]
                );
                return false;
            }
            if !map_leaf(root, va, pa, perms) {
                let _ = writeln!(
                    console,
                    "# ipc2c: place ok=0 proc={} err=MapLeaf va=0x{va:x}",
                    PROC_NAMES[proc]
                );
                return false;
            }
            va += 0x1000;
        }
    }
    // Trang cũ **không dùng** tới: bỏ mapping luôn (không để user chạm frame chết).
    while cursor < OLD_N[proc].load(Ordering::Acquire) as usize {
        let old_va = OLD_VA[proc][cursor].load(Ordering::Acquire);
        if old_va != 0 {
            let _ = clear_leaf(root, old_va);
        }
        cursor += 1;
    }
    true
}

/// Thay **toàn bộ** giai đoạn nạp: map 2 ELF tại `IPC_VA` + trang riêng `CROSS_VA` từ frame tái
/// dùng, đo lại PA trên **từng** cây bảng trang. Trả `false` ⇔ lệch (đã in lỗi **có tên**).
pub(crate) fn place_all(console: &mut Console) -> bool {
    if !place_elf(CLIENT, CLIENT_ELF, console) || !place_elf(SERVER, SERVER_ELF, console) {
        return false;
    }
    // Trang riêng của A: frame kế tiếp trong danh sách tái dùng của shell.
    let cross_index = ELF_PAGES[CLIENT].load(Ordering::Acquire) as usize;
    if cross_index >= OLD_N[CLIENT].load(Ordering::Acquire) as usize {
        let _ = writeln!(
            console,
            "# ipc2c: place ok=0 proc=a err=NoCrossFrame idx={cross_index}"
        );
        return false;
    }
    let cross = OLD_PA[CLIENT][cross_index].load(Ordering::Acquire);
    let cross_old_va = OLD_VA[CLIENT][cross_index].load(Ordering::Acquire);
    zero_page(cross);
    asm::write_u64(cross, CANARY);
    let root_a = ROOT[CLIENT].load(Ordering::Acquire);
    if cross_old_va != 0 && !clear_leaf(root_a, cross_old_va) {
        let _ = writeln!(console, "# ipc2c: place ok=0 err=ClearCross");
        return false;
    }
    if !map_leaf(root_a, CROSS_VA, cross, Perms::USER_RW) {
        let _ = writeln!(console, "# ipc2c: place ok=0 err=MapCross");
        return false;
    }
    CANARY_PA.store(cross, Ordering::Release);
    // ---- Đo lại **bằng walk thật** trên hai cây: cùng VA ⇒ PA khác, và đúng frame đã đặt.
    let root_b = ROOT[SERVER].load(Ordering::Acquire);
    let (Some(pa_a), Some(pa_b)) = (pa_of(root_a, IPC_VA), pa_of(root_b, IPC_VA)) else {
        let _ = writeln!(console, "# ipc2c: place ok=0 err=NotMapped");
        return false;
    };
    let (Some(cross_pa), Some(cross_b)) = (pa_of(root_a, CROSS_VA), pa_of(root_b, CROSS_VA)) else {
        // `CROSS_VA` **không** được map ở B — đúng hợp đồng ca âm.
        let pa = pa_of(root_a, CROSS_VA).unwrap_or(0);
        LOAD_PA_A.store(pa_a, Ordering::Release);
        LOAD_PA_B.store(pa_b, Ordering::Release);
        let _ = writeln!(
            console,
            "# ipc2c: maps same_va=0x{IPC_VA:x} va_a=0x{:x} va_b=0x{:x} same_va_ok={} pa_a=0x{pa_a:x} pa_b=0x{pa_b:x} pa_diff={} cr3_a=0x{root_a:x} cr3_b=0x{root_b:x} cr3_diff={} cross_va=0x{CROSS_VA:x} cross_pa=0x{pa:x} cross_in_b=0 stack_va_diff={} buf_pa_diff={} frame_src=reuse",
            ELF_BASE[CLIENT].load(Ordering::Acquire),
            ELF_BASE[SERVER].load(Ordering::Acquire),
            u8::from(ELF_BASE[CLIENT].load(Ordering::Acquire) == ELF_BASE[SERVER].load(Ordering::Acquire)),
            u8::from(pa_a != pa_b),
            u8::from(root_a != root_b),
            u8::from(STACK_TOP[CLIENT].load(Ordering::Acquire) != STACK_TOP[SERVER].load(Ordering::Acquire)),
            u8::from(BUF_PA[CLIENT].load(Ordering::Acquire) != BUF_PA[SERVER].load(Ordering::Acquire)),
        );
        return pa_a != pa_b && root_a != root_b && pa != 0;
    };
    let _ = (cross_pa, cross_b);
    let _ = writeln!(console, "# ipc2c: place ok=0 err=CrossMappedInB");
    false
}
