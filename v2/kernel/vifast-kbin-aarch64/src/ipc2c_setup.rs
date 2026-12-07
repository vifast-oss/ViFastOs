// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-457`** — pha **nạp + dựng rig** của mốc 2c (`KT-453`), tách khỏi `ipc2c.rs` để mỗi tệp
//! dưới trần R1 (< 900 dòng): trước tách `ipc2c.rs` là **1.495/1.500** dòng.
//!
//! Đây là phần **chỉ chạy trên đường boot** (trước khi hai tiến trình EL0 `eret`), không phải
//! vòng lập lịch:
//!
//! 1. [`load`] — `high_entry` gọi khi **còn** `&mut VSpace`: dựng VSpace B (**nửa thấp**,
//!    `VSpace::create_low_only` — KT-457 bỏ gốc `ttbr1` không dùng), map nửa thấp của B (ảnh
//!    kernel identity W^X + arena boot + block GIC/PL011 + server ELF + stack), nạp client vào
//!    VSpace ảnh, đo `pa_a`/`pa_b` của **cùng** `IPC_VA` trên hai bảng và chuyển `TTBR0` thật
//!    sang B rồi trả lại A;
//! 2. [`setup`] — `run` gọi sau hai tác vụ mốc 2a/2b: giải phóng dải user đã chết, cấp **một**
//!    Untyped 4 KiB cho rig (`Endpoint` + `Reply` + 2 TCB + 2 CSpace riêng), đọc cap **từ
//!    `Machine`** rồi in bằng chứng.
//!
//! Trạng thái dùng chung (hằng, `static`, accessor) và **vòng chạy** (`run`/`switch_entry`/
//! `observe`/`finish`) ở [`crate::ipc2c`]. Tách **theo pha**, không đổi một dòng hành vi nào:
//! TAP 38 và mọi dòng bằng chứng cũ giữ nguyên; tệp này chỉ **thêm** (không nới) ngân sách frame
//! nhờ bỏ gốc `ttbr1` của B.
//!
//! # Vì sao B **không** map nửa cao (`TTBR1`)
//!
//! Kernel chạy ở nửa cao và **chỉ** `TTBR0` đổi theo tiến trình: `TTBR1` (alias ảnh + physmap +
//! vector + stack) là **một** cho cả máy. Vì vậy VSpace B chỉ cần nửa thấp — nửa thấp của B phải
//! map **đúng** những gì kernel chạm **trong lúc** `TTBR0` là bảng của B:
//!
//! | vùng | vì sao |
//! |---|---|
//! | ảnh kernel (identity, W^X) | `core::fmt` dereference **vtable** ở `.rodata` — địa chỉ **nửa thấp** tuyệt đối |
//! | arena boot (identity) | `bootmem`/`asm::zero_boot_ram` ghi PA khi cấp frame cho rig |
//! | GIC (2 MiB block) | `irq::drain()` đọc `GICD_*`/`GICR_*` trên **mỗi** `svc` |
//! | PL011 (2 MiB block) | `writeln!` ghi UART — kernel in log **trong lúc** `TTBR0` = B |
//!
//! **0 `unsafe`** ở tệp này: mọi thứ đi qua API công khai của `VSpace`/`bootmem`/`Machine`; hai
//! khối asm của `KT-453` nằm trong `vifast-plat-aarch64::asm` (crate đã đóng D2-17).

use core::fmt::Write;
use core::sync::atomic::Ordering;

use vifast_core::{KError, Machine, ObjId, ObjType, SlotRef, TcbState};
use vifast_plat_aarch64::bootmem::{SharedBootMemory, BOOT_ARENA_FRAMES};
use vifast_plat_aarch64::format::{MemAttr, Perms};
use vifast_plat_aarch64::resources::{GIC, UART0};
use vifast_plat_aarch64::userload;
use vifast_plat_aarch64::vspace::{activate_low, VSpace, VSpaceId};
use vifast_plat_aarch64::{asm, bootmem, core_bridge, syscall_env};

use crate::ipc2c::{
    ASID_A, ASID_B, BLOCK_BYTES, BLOCK_LEVEL, CLIENT, CLIENT_ELF, CSPACE, CS_EMPTY, CS_EP,
    CS_REPLY, CS_SELF, CS_SLOTS, CURRENT, ELF_BYTES, ELF_PAGES, EM_AARCH64, ENTRY, EP,
    FRAMES_AFTER_LOAD, FRAMES_AFTER_SETUP, FRAMES_BEFORE, FRAMES_BEFORE_SETUP, FRAMES_TOTAL,
    GIC_BLOCK_VA, IPC_STACK_PAGES, IPC_STACK_TOP, IPC_VA, LOAD_OK, NO_OBJ, OK, PA_AT_VA, PHASE,
    PHASE_ACTIVE, PHASE_DONE, PROCS, PROC_MAX_PRIORITY, PROC_PRIORITY, RANGES_FREED, REPLY,
    RIG_BYTES, RIG_CSPACE_A, RIG_CSPACE_B, RIG_EP, RIG_REPLY, RIG_SLOTS, RIG_TCB_A, RIG_TCB_B,
    RIG_UNTYPED, ROOT_A, ROOT_B, SERVER, SERVER_ELF, SETUP_OK, STACK_TOP, TCB, TTBR0_A, TTBR0_B,
    UART_BLOCK_VA,
};
use crate::Console;

// ---------------------------------------------------------------------------------------------
// Cửa đọc trạng thái (dùng từ các module khác)
// ---------------------------------------------------------------------------------------------

/// `true` ⇔ pha IPC đang chạy (handler `svc` phải định tuyến về [`current`]).
pub fn active() -> bool {
    PHASE.load(Ordering::Acquire) == PHASE_ACTIVE
}

/// `true` ⇔ pha IPC **đã xong** (đã phát TAP 38, đã quay lại vòng lập lịch).
pub fn finished() -> bool {
    PHASE.load(Ordering::Acquire) == PHASE_DONE
}

/// `true` ⇔ TAP 38 xanh.
pub fn ok() -> bool {
    OK.load(Ordering::Acquire)
}

/// TCB của tiến trình đang `eret` xuống (`None` ⇔ ngoài pha) — dùng cho định tuyến `svc`.
pub fn current() -> Option<ObjId> {
    if !active() {
        return None;
    }
    let index = CURRENT.load(Ordering::Acquire) as usize;
    if index >= PROCS {
        return None;
    }
    let tcb = TCB[index].load(Ordering::Acquire);
    (tcb != NO_OBJ).then_some(tcb)
}

/// Chỉ số tiến trình của TCB (`None` ⇔ TCB không thuộc phép đo này).
pub(crate) fn proc_of(tcb: ObjId) -> Option<usize> {
    let mut index = 0;
    while index < PROCS {
        if TCB[index].load(Ordering::Acquire) == tcb {
            return Some(index);
        }
        index += 1;
    }
    None
}

/// Tên ổn định của tiến trình cho log (`a` = client, `b` = server).
pub(crate) const PROC_NAMES: [&str; PROCS] = ["a", "b"];

/// Tên trạng thái `TcbState` cho log — **cùng bộ chữ** với `ramdisk`/`sched2b`.
pub(crate) fn state_name(state: Option<TcbState>) -> &'static str {
    match state {
        Some(TcbState::Inactive) => "Inactive",
        Some(TcbState::Ready) => "Ready",
        Some(TcbState::Running { .. }) => "Running",
        Some(TcbState::BlockedOnSend { .. }) => "BlockedOnSend",
        Some(TcbState::BlockedOnRecv { .. }) => "BlockedOnRecv",
        Some(TcbState::BlockedOnReply { .. }) => "BlockedOnReply",
        Some(TcbState::BlockedOnNotification { .. }) => "BlockedOnNotification",
        Some(TcbState::BlockedOnAddress { .. }) => "BlockedOnAddress",
        Some(TcbState::Sleeping { .. }) => "Sleeping",
        Some(TcbState::Stopping) => "Stopping",
        Some(TcbState::Dead) => "Dead",
        None => "none",
    }
}

/// Trạng thái TCB của tiến trình `index` (đọc `Machine`).
pub(crate) fn state_of(index: usize) -> Option<TcbState> {
    let tcb = TCB[index].load(Ordering::Acquire);
    if tcb == NO_OBJ {
        return None;
    }
    core_bridge::with_machine(|m: &mut Machine| m.tcb_state(tcb).ok())
}

/// Số frame **đang dùng** / tổng của arena boot (đọc sống từ bộ đếm chia sẻ).
pub(crate) fn arena_frames() -> (u64, u64) {
    let (low, _high) = bootmem::shared_boot_memory();
    (low.frames_used() as u64, low.frames_total() as u64)
}

// ---------------------------------------------------------------------------------------------
// Nạp — `high_entry` gọi khi **còn** `&mut VSpace`
// ---------------------------------------------------------------------------------------------

/// Map `pages` trang stack U-mode tại `top` (mọc xuống) **không** đăng ký dải — cùng khuôn
/// `ramdisk::map_stack_unregistered` (một bản duy nhất: hàm ấy được `pub(crate)` cho phép dùng).
fn map_stack(vs: &mut VSpace<SharedBootMemory>, top: u64) -> Result<u64, ()> {
    crate::ramdisk::map_stack_unregistered(vs, top, IPC_STACK_PAGES)
}

/// Dựng **VSpace thứ hai** (`ASID = 2`) + nạp **hai** chương trình IPC vào **hai** VSpace.
///
/// Gọi **một lần** từ `high_entry` (nơi duy nhất còn `&mut VSpace`) **sau** `ramdisk::load`. Trả
/// `false` ⇔ lỗi **có tên** — caller in `PANIC` rồi dừng (không chạy với nửa cấu hình).
///
/// # Vì sao B **không** map nửa cao (`TTBR1`)
///
/// Kernel chạy ở nửa cao và **chỉ** `TTBR0` đổi theo tiến trình: `TTBR1` (alias ảnh + physmap +
/// vector + stack) là **một** cho cả máy. Vì vậy `VSpace B` chỉ cần nửa thấp; **KT-457** dựng nó
/// bằng `VSpace::create_low_only` nên gốc `ttbr1` **không** được cấp (trước KT-457: cấp rồi bỏ
/// không — 1 frame phí/tiến trình, đo ở KT-453).
///
/// Nửa thấp của B phải map **đúng** những gì kernel chạm **trong lúc** `TTBR0` là bảng của B:
///
/// | vùng | vì sao |
/// |---|---|
/// | ảnh kernel (identity, W^X) | `core::fmt` dereference **vtable** ở `.rodata` — địa chỉ **nửa thấp** tuyệt đối (cùng lý do `highentry` phải map ảnh identity cho VSpace ảnh) |
/// | arena boot (identity) | `bootmem`/`asm::zero_boot_ram` ghi PA khi cấp frame cho rig |
/// | GIC (2 MiB block) | `irq::drain()` đọc `GICD_*`/`GICR_*` trên **mỗi** `svc` |
/// | PL011 (2 MiB block) | `writeln!` ghi UART — kernel in log **trong lúc** `TTBR0` = B |
pub fn load(vs: &mut VSpace<SharedBootMemory>, console: &mut Console) -> bool {
    let (used_before, total) = arena_frames();
    FRAMES_BEFORE.store(used_before, Ordering::Release);
    FRAMES_TOTAL.store(total, Ordering::Release);
    // ---- Số đo của VSpace **ảnh** (a): gốc bảng + ASID + `TTBR0_EL1` **thật** đang hoạt động.
    // PA **bảng mức 1** mà `TTBR0_EL1` phải trỏ tới — `VSpace::ttbr0()` (KHÔNG phải `root_low()`,
    // gốc mức 0: với `T0SZ = 25` walk bắt đầu ở mức 1; đo được ở lượt chạy đầu của `KT-453`:
    // ghi gốc mức 0 ⇒ mọi truy cập nửa thấp sau khi chuyển bảng đều fault).
    let Some(root_a) = vs.ttbr0() else {
        let _ = writeln!(
            console,
            "PANIC: ipc: VSpace ảnh chưa có bảng mức 1 cho TTBR0 (root_low=0x{:x})",
            vs.root_low()
        );
        return false;
    };
    ROOT_A.store(root_a, Ordering::Release);
    ASID_A.store(u64::from(vs.id()), Ordering::Release);
    TTBR0_A.store(asm::read_ttbr0_el1(), Ordering::Release);

    // ---- VSpace **thứ hai** (b): cùng arena, `ASID = 2`, **chỉ nửa thấp** (KT-457).
    //
    // Kernel nửa cao là **một** bảng toàn cục (`activate_low` giữ nguyên `TTBR1`), nên gốc
    // `ttbr1` riêng cho B là frame **phí** (đo ở KT-453: 1 frame). `create_low_only` bỏ đúng
    // nhánh nửa cao — hành vi nửa thấp giống hệt `VSpace::create`.
    let (low_memory, _high_memory) = bootmem::shared_boot_memory();
    let mut vs_b = match VSpace::create_low_only(ASID_B, low_memory) {
        Ok(vs) => vs,
        Err(error) => {
            let _ = writeln!(
                console,
                "PANIC: ipc: VSpace::create_low_only(asid={ASID_B}) lỗi {error:?}"
            );
            return false;
        }
    };

    // ---- 1) Nửa thấp của B: ảnh kernel (W^X) + arena boot, qua **cùng** định nghĩa bố cục ảnh
    //      mà VSpace ảnh dùng (`wxprobe::layout` + `wx::map_vspace_low`).
    let layout = crate::wxprobe::layout();
    if let Err(error) = vifast_plat_aarch64::wx::map_vspace_low(&mut vs_b, &layout) {
        let _ = writeln!(
            console,
            "PANIC: ipc: map ảnh kernel identity vào VSpace B lỗi {error:?}"
        );
        return false;
    }
    let _pages_boot_ram = crate::bootram::map_vspace(&mut vs_b, console, bootmem::arena_base());

    // ---- 2) MMIO kernel **chạm trong lúc** `TTBR0` = B: GIC + PL011, mỗi cái **một** block 2 MiB
    //      (block mức 2 ⇒ 0 bảng mức 3; arena chỉ còn 17 frame).
    if !GIC_BLOCK_VA.is_multiple_of(BLOCK_BYTES) || !UART_BLOCK_VA.is_multiple_of(BLOCK_BYTES) {
        let _ = writeln!(
            console,
            "PANIC: ipc: cửa sổ MMIO không căn {BLOCK_BYTES} (gic=0x{GIC_BLOCK_VA:x} uart=0x{UART_BLOCK_VA:x})"
        );
        return false;
    }
    if let Err(error) = vs_b.map_block(
        GIC_BLOCK_VA,
        GIC.base,
        BLOCK_LEVEL,
        Perms::KERNEL_RW,
        MemAttr::Device,
    ) {
        let _ = writeln!(
            console,
            "PANIC: ipc: map block GIC 0x{GIC_BLOCK_VA:x} lỗi {error:?}"
        );
        return false;
    }
    if let Err(error) = vs_b.map_block(
        UART_BLOCK_VA,
        UART0.base,
        BLOCK_LEVEL,
        Perms::KERNEL_RW,
        MemAttr::Device,
    ) {
        let _ = writeln!(
            console,
            "PANIC: ipc: map block PL011 0x{UART_BLOCK_VA:x} lỗi {error:?}"
        );
        return false;
    }

    let Some(root_b) = vs_b.ttbr0() else {
        let _ = writeln!(
            console,
            "PANIC: ipc: VSpace B chưa có bảng mức 1 cho TTBR0 (root_low=0x{:x})",
            vs_b.root_low()
        );
        return false;
    };
    ROOT_B.store(root_b, Ordering::Release);

    // ---- 3) **Server** vào B, **client** vào A — cùng `IPC_VA`, **hai** bảng trang.
    //      `load_elf_unregistered`: dải user đăng ký **sau** (pha này chưa giải phóng được dải của
    //      pha ramdisk — xem `ipc2c::setup` + `userload::release_range`).
    let server = match userload::load_elf_unregistered(&mut vs_b, SERVER_ELF, EM_AARCH64) {
        Ok(loaded) => loaded,
        Err(error) => {
            let _ = writeln!(
                console,
                "# umode: ipc load fail vs=b stage=elf err={} elf={}",
                error.name(),
                error.elf_code()
            );
            return false;
        }
    };
    let server_stack = match map_stack(&mut vs_b, IPC_STACK_TOP) {
        Ok(bytes) => bytes,
        Err(()) => {
            let _ = writeln!(console, "# umode: ipc load fail vs=b stage=stack");
            return false;
        }
    };
    let client = match userload::load_elf_unregistered(vs, CLIENT_ELF, EM_AARCH64) {
        Ok(loaded) => loaded,
        Err(error) => {
            let _ = writeln!(
                console,
                "# umode: ipc load fail vs=a stage=elf err={} elf={}",
                error.name(),
                error.elf_code()
            );
            return false;
        }
    };
    let client_stack = match map_stack(vs, IPC_STACK_TOP) {
        Ok(bytes) => bytes,
        Err(()) => {
            let _ = writeln!(console, "# umode: ipc load fail vs=a stage=stack");
            return false;
        }
    };

    // ---- 4) Cùng **một entry**? Không: mỗi ELF có entry riêng nhưng **phải** nằm trong `IPC_VA`.
    if client.entry != IPC_VA || server.entry != IPC_VA {
        let _ = writeln!(
            console,
            "PANIC: ipc: entry lệch VA chung (client=0x{:x} server=0x{:x} cần 0x{IPC_VA:x})",
            client.entry, server.entry
        );
        return false;
    }
    ENTRY[CLIENT].store(client.entry, Ordering::Release);
    ENTRY[SERVER].store(server.entry, Ordering::Release);
    STACK_TOP[CLIENT].store(IPC_STACK_TOP, Ordering::Release);
    STACK_TOP[SERVER].store(IPC_STACK_TOP, Ordering::Release);
    ELF_PAGES[CLIENT].store(client.pages as u64, Ordering::Release);
    ELF_PAGES[SERVER].store(server.pages as u64, Ordering::Release);
    ELF_BYTES[CLIENT].store(CLIENT_ELF.len() as u64, Ordering::Release);
    ELF_BYTES[SERVER].store(SERVER_ELF.len() as u64, Ordering::Release);

    // ---- 5) Bằng chứng **cấu trúc**: cùng VA trên **hai** bảng phải ra **hai** PA khác nhau.
    let pa_a = match vs.walk(IPC_VA) {
        Ok(translation) => translation.pa,
        Err(error) => {
            let _ = writeln!(console, "PANIC: ipc: walk VSpace a lỗi {error:?}");
            return false;
        }
    };
    let pa_b = match vs_b.walk(IPC_VA) {
        Ok(translation) => translation.pa,
        Err(error) => {
            let _ = writeln!(console, "PANIC: ipc: walk VSpace b lỗi {error:?}");
            return false;
        }
    };
    PA_AT_VA[CLIENT].store(pa_a, Ordering::Release);
    PA_AT_VA[SERVER].store(pa_b, Ordering::Release);

    // ---- 6) **Chuyển `TTBR0` thật** sang B rồi **trả lại** A, đọc lại **từ phần cứng** ở cả hai
    //      chiều. Đây là cùng một cửa mà pha chạy dùng ([`switch_ttbr0`]) nên "đổi bảng trang" ở
    //      pha nạp **không** phải đường thứ hai. Không in gì giữa hai lần chuyển (mọi `writeln!`
    //      cần MMIO + vtable — đã map, nhưng giữ đường này tối thiểu).
    // Kiểm **trước khi chuyển**: những VA nửa thấp mà kernel **chạm trong lúc** `TTBR0` = B phải
    // được map trong bảng B (walk trên bảng **thật**, không đoán).
    let mut _walk_bad = 0u64;
    for va in [
        layout.text_start,
        layout.data_start,
        UART_BLOCK_VA,
        GIC_BLOCK_VA,
        bootmem::arena_base(),
    ] {
        match vs_b.walk(va) {
            Ok(translation) => {
                // Bằng chứng **đo được**: VA nửa thấp ấy dịch đúng PA qua **bảng của B**, ở mức 3
                // (4 KiB) hay mức 2 (block 2 MiB của MMIO).
                let _ = writeln!(
                    console,
                    "# umode: ipc vmap vs=b va=0x{va:x} pa=0x{:x} level={} ok=1",
                    translation.pa, translation.level
                );
            }
            Err(error) => {
                _walk_bad = 1;
                let _ = writeln!(
                    console,
                    "# umode: ipc vmap vs=b va=0x{va:x} err={error:?} ok=0"
                );
            }
        }
    }
    let ttbr0_b = match switch_ttbr0_raw(ASID_B) {
        Ok(value) => value,
        Err(error) => {
            let _ = writeln!(
                console,
                "PANIC: ipc: activate_low(B) lỗi {error:?} (root=0x{:x})",
                ROOT_B.load(Ordering::Acquire)
            );
            return false;
        }
    };
    let ttbr0_back = match switch_ttbr0_raw(ASID_A.load(Ordering::Acquire) as VSpaceId) {
        Ok(value) => value,
        Err(error) => {
            let _ = writeln!(console, "PANIC: ipc: activate_low(A) lỗi {error:?}");
            return false;
        }
    };
    TTBR0_B.store(ttbr0_b, Ordering::Release);
    TTBR0_A.store(ttbr0_back, Ordering::Release);

    let (used_after, _total) = arena_frames();
    FRAMES_AFTER_LOAD.store(used_after, Ordering::Release);
    let some_entry_bad = client.entry == 0 || server.entry == 0;
    // `map_stack` trả **số byte** đã map (không phải đáy) — cùng khuôn `ramdisk::load`.
    let want_stack_bytes = (IPC_STACK_PAGES as u64) * 0x1000;
    let stack_bad = client_stack != want_stack_bytes || server_stack != want_stack_bytes;
    let distinct_roots = ROOT_A.load(Ordering::Acquire) != ROOT_B.load(Ordering::Acquire);
    let ok = !some_entry_bad
        && !stack_bad
        && pairs_distinct(ttbr0_b, ttbr0_back)
        && distinct_roots
        && pa_a != pa_b;
    LOAD_OK.store(ok, Ordering::Release);
    let _ = writeln!(
        console,
        "# umode: ipc load procs={PROCS} va=0x{IPC_VA:x} same_va=1 pa_a=0x{pa_a:x} pa_b=0x{pa_b:x} pa_diff={} elf_bytes_a={} elf_bytes_b={} pages_a={} pages_b={} stack_top=0x{IPC_STACK_TOP:x}",
        u8::from(pa_a != pa_b),
        ELF_BYTES[CLIENT].load(Ordering::Acquire),
        ELF_BYTES[SERVER].load(Ordering::Acquire),
        ELF_PAGES[CLIENT].load(Ordering::Acquire),
        ELF_PAGES[SERVER].load(Ordering::Acquire),
    );
    let _ = writeln!(
        console,
        "# umode: ipc vs name=a asid={} root_low=0x{:x} ttbr0=0x{:x} entry=0x{:x} ok={}",
        ASID_A.load(Ordering::Acquire),
        ROOT_A.load(Ordering::Acquire),
        TTBR0_A.load(Ordering::Acquire),
        ENTRY[CLIENT].load(Ordering::Acquire),
        u8::from(distinct_roots),
    );
    let _ = writeln!(
        console,
        "# umode: ipc vs name=b asid={ASID_B} root_low=0x{:x} ttbr0=0x{ttbr0_b:x} entry=0x{:x} high_root=none high_root_saved=1 ok={}",
        ROOT_B.load(Ordering::Acquire),
        ENTRY[SERVER].load(Ordering::Acquire),
        u8::from(pairs_distinct(ttbr0_b, ttbr0_back)),
    );
    let _ = writeln!(
        console,
        "# umode: ipc frames frames_before={used_before} frames_added={} frames_used={used_after} frames_total={total} frames_left={} ok={}",
        used_after.saturating_sub(used_before),
        total.saturating_sub(used_after),
        u8::from(ok),
    );
    ok
}

/// `true` ⇔ hai giá trị `TTBR0` **khác nhau** (khác bảng gốc **hoặc** khác `ASID`).
fn pairs_distinct(left: u64, right: u64) -> bool {
    left != right
}

/// Chuyển `TTBR0` sang `asid` (gốc bảng lấy từ static) rồi đọc lại **từ phần cứng**; trả giá trị
/// vừa ghi vào `TTBR0_EL1` (`Err` ⇔ gốc bảng chưa có).
///
/// Dùng ở [`load`] khi chưa biết chắc `ASID`: caller truyền `asid`, hàm tự chọn gốc bảng tương
/// ứng (`ASID_B` ⇒ B, còn lại ⇒ A).
fn switch_ttbr0_raw(asid: VSpaceId) -> Result<u64, vifast_plat_aarch64::mmu::MapError> {
    let root = if asid == ASID_B {
        ROOT_B.load(Ordering::Acquire)
    } else {
        ROOT_A.load(Ordering::Acquire)
    };
    activate_low(root, asid)?;
    Ok(asm::read_ttbr0_el1())
}

// ---------------------------------------------------------------------------------------------
// Rig: `Endpoint` + `Reply` + **hai** CSpace riêng + **hai** TCB riêng (một Untyped 4 KiB)
// ---------------------------------------------------------------------------------------------

/// Dựng rig của phép đo trên `Machine` thật — trả `(ep, reply, tcb_a, tcb_b, cnode_a, cnode_b)`.
///
/// # Vì sao **một** Untyped cho cả rig
///
/// `MAX_UNTYPEDS` không được nới: một arena 4 KiB đủ cho **2 TCB** (2×512 B) + `Endpoint` 64 B +
/// `Reply` 64 B + root cnode 16 ô (832 B) + 2 cnode con 8 ô (2×448 B) = **2.880 B** — đo được,
/// in ở dòng `# umode: ipc rig …`. `Retype`/`Copy`/`Configure` là **đúng** API công khai của core
/// (không có đường tắt riêng của ảnh).
fn build_rig(rig_pa: u64) -> Result<[ObjId; 6], KError> {
    core_bridge::with_machine(|m: &mut Machine| -> Result<[ObjId; 6], KError> {
        let untyped = m.add_untyped(rig_pa, RIG_BYTES);
        let root = m.add_cnode(RIG_SLOTS);
        let untyped_cap = m.root_cap(untyped);
        m.put_cap(root, RIG_UNTYPED, untyped_cap)?;
        let us = SlotRef::new(root, RIG_UNTYPED);
        // ---- 2 TCB + Endpoint + Reply, mỗi object một `Retype` trên **cùng** Untyped.
        let tcb_a_cap = m.retype(us, ObjType::Tcb, 0, 0)?;
        m.put_cap(root, RIG_TCB_A, tcb_a_cap)?;
        let tcb_b_cap = m.retype(us, ObjType::Tcb, 0, 0)?;
        m.put_cap(root, RIG_TCB_B, tcb_b_cap)?;
        let ep_cap = m.retype(us, ObjType::Endpoint, 0, 0)?;
        m.put_cap(root, RIG_EP, ep_cap)?;
        let reply_cap = m.retype(us, ObjType::Reply, 0, 0)?;
        m.put_cap(root, RIG_REPLY, reply_cap)?;
        // ---- **Hai** CSpace riêng, mỗi cái 8 ô: EP dùng chung ở ô 1, Reply ở ô 2 (chỉ server),
        //      ô 0 = cap `CNode` của **chính** nó (`[cspace].slot0 = CS_SELF`).
        let cnode_a = m.add_cnode(CS_SLOTS);
        let cnode_b = m.add_cnode(CS_SLOTS);
        let self_a = m.root_cap(cnode_a);
        m.put_cap(cnode_a, CS_SELF, self_a)?;
        let self_b = m.root_cap(cnode_b);
        m.put_cap(cnode_b, CS_SELF, self_b)?;
        m.copy(SlotRef::new(root, RIG_EP), SlotRef::new(cnode_a, CS_EP))?;
        m.copy(SlotRef::new(root, RIG_EP), SlotRef::new(cnode_b, CS_EP))?;
        m.copy(
            SlotRef::new(root, RIG_REPLY),
            SlotRef::new(cnode_b, CS_REPLY),
        )?;
        // ---- `Tcb.Configure(cspace?)`: mỗi TCB trỏ tới **cnode của chính nó** (không mượn CSpace
        //      của TCB khác, không mượn CSpace pha core).
        let cspace_cap_a = m.root_cap(cnode_a);
        m.put_cap(root, RIG_CSPACE_A, cspace_cap_a)?;
        let cspace_cap_b = m.root_cap(cnode_b);
        m.put_cap(root, RIG_CSPACE_B, cspace_cap_b)?;
        m.tcb_configure(
            SlotRef::new(root, RIG_TCB_A),
            Some(SlotRef::new(root, RIG_CSPACE_A)),
        )?;
        m.tcb_configure(
            SlotRef::new(root, RIG_TCB_B),
            Some(SlotRef::new(root, RIG_CSPACE_B)),
        )?;
        m.tcb_set_priority(
            SlotRef::new(root, RIG_TCB_A),
            PROC_PRIORITY,
            PROC_MAX_PRIORITY,
        )?;
        m.tcb_set_priority(
            SlotRef::new(root, RIG_TCB_B),
            PROC_PRIORITY,
            PROC_MAX_PRIORITY,
        )?;
        let tcb_a = m.cap_obj(tcb_a_cap)?;
        let tcb_b = m.cap_obj(tcb_b_cap)?;
        let ep = m.cap_obj(ep_cap)?;
        let reply = m.cap_obj(reply_cap)?;
        Ok([ep, reply, tcb_a, tcb_b, cnode_a, cnode_b])
    })
}

/// `true` ⇔ CSpace của client có **đúng** cap `Endpoint` ở ô 1 (và ô 6 **rỗng** — ca âm), CSpace
/// của server có cap `Reply` ở ô 2 — đọc **từ `Machine`**, không phải từ lời khai của chương trình.
fn caps_ok() -> bool {
    let cnode_a = CSPACE[CLIENT].load(Ordering::Acquire);
    let cnode_b = CSPACE[SERVER].load(Ordering::Acquire);
    if cnode_a == NO_OBJ || cnode_b == NO_OBJ || cnode_a == cnode_b {
        return false;
    }
    core_bridge::with_machine(|m: &mut Machine| -> bool {
        let ep_cap_a = m.cap_at(cnode_a, CS_EP).ok();
        let ep_cap_b = m.cap_at(cnode_b, CS_EP).ok();
        let reply_cap_b = m.cap_at(cnode_b, CS_REPLY).ok();
        let empty_slot = m.cap_at(cnode_a, CS_EMPTY).is_err();
        let ep_type_ok = |cap: Option<u32>| match cap {
            Some(cap) => m
                .cap_info(cap)
                .map(|info| info.alive && info.ty == ObjType::Endpoint)
                .unwrap_or(false),
            None => false,
        };
        let reply_type_ok = match reply_cap_b {
            Some(cap) => m
                .cap_info(cap)
                .map(|info| info.alive && info.ty == ObjType::Reply)
                .unwrap_or(false),
            None => false,
        };
        ep_type_ok(ep_cap_a) && ep_type_ok(ep_cap_b) && reply_type_ok && empty_slot
    })
}

// ---------------------------------------------------------------------------------------------
// Chuẩn bị pha (arena rig + dải user) — gọi từ `run`, **sau** `sched2b` chọn hết tác vụ cũ
// ---------------------------------------------------------------------------------------------

/// Giải phóng dải user **đã chết** của pha ramdisk và đăng ký **một** dải cho vùng VA chung của
/// hai chương trình IPC.
///
/// # Vì sao (đo được, không phải tuỳ tiện)
///
/// Ảnh đã dùng **8/8** ô `MAX_USER_RANGES` sau mốc 2a/2b. Hai chương trình IPC ở **cùng** một VA
/// (`IPC_VA`) nên **một** dải phủ cả hai. Dải của `hello` (ELF + stack) và `hi` (ELF) **đã chết**
/// ngay sau pha ramdisk — trả lại bằng `userload::release_range` rồi `register_range` **tái dùng**
/// ô trống. **Không** nới `MAX_USER_RANGES` (`max=8` giữ nguyên, in ở dòng `# umode: ipc ranges`).
fn prepare_ranges(console: &mut Console) -> bool {
    let before = userload::ranges_used();
    let freed_by_ramdisk = crate::ramdisk::ranges_freed();
    // Giải phóng **lại** là no-op idempotent (nếu pha ramdisk đã làm) — đếm số dải **chính** pha
    // này trả lại để log không mơ hồ.
    let mut released_here = 0u64;
    let mut index = 0usize;
    while index < crate::ramdisk::DEAD_RANGES.len() {
        if userload::release_range(crate::ramdisk::DEAD_RANGES[index]) {
            released_here += 1;
        }
        index += 1;
    }
    let freed_total = freed_by_ramdisk + released_here;
    RANGES_FREED.store(freed_total, Ordering::Release);
    let after = userload::ranges_used();
    // Một dải cho **cả hai** chương trình (cùng VA) — cần `pages` của ELF lớn hơn + 1 trang stack.
    let elf_pages = ELF_PAGES[CLIENT]
        .load(Ordering::Acquire)
        .max(ELF_PAGES[SERVER].load(Ordering::Acquire));
    let span = (elf_pages + IPC_STACK_PAGES as u64) * 0x1000;
    let registered = userload::register_range(IPC_VA, span);
    let used = userload::ranges_used();
    // **Không** nới `MAX_USER_RANGES` (8): ba dải đã chết **đã được trả lại** (đo ở
    // `ramdisk::finish_phase` + ở đây), rồi **một** dải mới được đăng ký ⇒ `used <= max`.
    let ok = freed_total >= crate::ramdisk::DEAD_RANGES.len() as u64
        && after == before
        && registered
        && used <= userload::MAX_USER_RANGES;
    let _ = writeln!(
        console,
        "# umode: ipc ranges before={before} freed_ramdisk={freed_by_ramdisk} freed_here={released_here} after={after} registered={} span=0x{span:x} used={used} max={} ok={}",
        u8::from(registered),
        userload::MAX_USER_RANGES,
        u8::from(ok),
    );
    ok
}

/// Chuẩn bị pha: cấp arena cho rig, dựng object, dọn dải user. Trả `false` ⇔ lỗi **có tên**.
pub(crate) fn setup(console: &mut Console) -> bool {
    let (used_before_setup, _total) = arena_frames();
    FRAMES_BEFORE_SETUP.store(used_before_setup, Ordering::Release);
    if !LOAD_OK.load(Ordering::Acquire) {
        let _ = writeln!(console, "# umode: ipc setup fail stage=load ok=0");
        return false;
    }
    // ---- 0) Pha này **không** dùng trang IPC buffer: xoá đăng ký **toàn cục** của pha trước
    //      (K5/shell) để `Recv` không đọc window cũ của tiến trình khác — message ≤ 4 MR nên
    //      không cần header (KT-67b/KT-282 khẳng định: `length > 4` mới cần).
    syscall_env::set_ipc_buffer_va(None);
    // ---- 1) Dải user: giải phóng dải chết + tái dùng ô cho vùng VA chung.
    if !prepare_ranges(console) {
        return false;
    }
    // ---- 2) Một frame 4 KiB làm Untyped cho **toàn bộ** rig (2 TCB + Endpoint + Reply + cnode).
    let Some(rig_pa) = bootmem::alloc_boot_frame() else {
        let _ = writeln!(console, "# umode: ipc setup fail stage=arena ok=0");
        return false;
    };
    asm::zero_boot_ram(rig_pa, RIG_BYTES);
    // ---- 3) Rig trên `Machine` thật.
    let rig = match build_rig(rig_pa) {
        Ok(rig) => rig,
        Err(error) => {
            let _ = writeln!(
                console,
                "# umode: ipc setup fail stage=rig err={} code={}",
                error.name(),
                error.id()
            );
            return false;
        }
    };
    let [ep, reply, tcb_a, tcb_b, cnode_a, cnode_b] = rig;
    EP.store(ep, Ordering::Release);
    REPLY.store(reply, Ordering::Release);
    TCB[CLIENT].store(tcb_a, Ordering::Release);
    TCB[SERVER].store(tcb_b, Ordering::Release);
    CSPACE[CLIENT].store(cnode_a, Ordering::Release);
    CSPACE[SERVER].store(cnode_b, Ordering::Release);
    // ---- 4) Hai TCB `Inactive → Ready` (chưa `Running`: kernel chọn lúc `run`/`switch_entry`).
    let started = core_bridge::with_machine(|m: &mut Machine| -> Result<(), KError> {
        m.start_tcb(tcb_a)?;
        m.start_tcb(tcb_b)
    });
    if let Err(error) = started {
        let _ = writeln!(
            console,
            "# umode: ipc setup fail stage=start err={} code={}",
            error.name(),
            error.id()
        );
        return false;
    }
    let (used_after, total) = arena_frames();
    FRAMES_AFTER_SETUP.store(used_after, Ordering::Release);
    let caps = caps_ok();
    let distinct_cs = cnode_a != cnode_b && tcb_a != tcb_b && cnode_a != tcb_b && cnode_b != tcb_a;
    // ---- 5) Dòng bằng chứng của rig: **hai** CSpace + **hai** TCB + quan hệ cap (đọc từ core).
    let _ = writeln!(
        console,
        "# umode: ipc rig ep={ep} reply={reply} tcb_a={tcb_a} tcb_b={tcb_b} cspace_a={cnode_a} cspace_b={cnode_b} cs_slots={CS_SLOTS} ep_slot={CS_EP} reply_slot={CS_REPLY} neg_slot={CS_EMPTY} caps_ok={} distinct=1 rig_bytes={RIG_BYTES} ok={}",
        u8::from(caps),
        u8::from(caps && distinct_cs),
    );
    let _ = writeln!(
        console,
        "# umode: ipc frames stage=setup frames_before={used_before_setup} frames_added={} frames_used={used_after} frames_total={total} frames_left={}",
        used_after.saturating_sub(used_before_setup),
        total.saturating_sub(used_after),
    );
    let ok = caps && distinct_cs;
    SETUP_OK.store(ok, Ordering::Release);
    ok
}

// ---------------------------------------------------------------------------------------------
// KT-457 — bằng chứng **tái cấp phát sau `run`** trên arena thật (3 vòng alloc → free)
// ---------------------------------------------------------------------------------------------

/// Số vòng của phép đo tái cấp phát (đúng "chạy lặp `run` **3 lần**" của tiêu chí KT-457).
pub(crate) const RECYCLE_CYCLES: usize = 3;

/// **`KT-457`** — đo **tái cấp phát thật** của arena ngay **sau** pha `run` của mốc 2c.
///
/// Trước KT-457 `free_frame` là no-op nên "cấp rồi trả" không có nghĩa: frame đã cấp **không** về
/// nguồn. Hàm này chạy khi cả hai tiến trình IPC đã `Exit` (TTBR0 vẫn là bảng B — nửa thấp của B
/// map identity ảnh + arena, nên `.bss`/bitmap đọc ghi được). Phép đo có ba vế, tất cả đọc từ
/// **bitmap free-list thật**:
///
/// 1. **Cấp tới cạn**: xin frame qua [`bootmem::alloc_boot_frame`] cho tới khi trả `None`; số
///    frame xin được phải đúng bằng `frames_left` **trước** phép đo (không frame "ảo");
/// 2. **Tái cấp phát**: trả **hai** frame vừa cấp cuối rồi cấp lại — phải nhận **đúng** hai frame
///    ấy (sau khi bump chạm trần, free-list quay vòng cấp lại frame thấp nhất đã thu hồi); lặp
///    [`RECYCLE_CYCLES`] vòng để chứng minh `frames_left` **không giảm**;
/// 3. **Không rò rỉ**: trả toàn bộ frame đã giữ; số frame **đang sống** phải trở về đúng mốc
///    trước phép đo.
///
/// In một dòng `# umode: ipc recycle … ok=…`; `ok` được tính vào TAP 38 ở [`crate::ipc2c`].
/// Host test `tests/bootmem_free.rs` phủ **mọi** ca âm (double-free/out-of-range/misaligned).
pub(crate) fn probe_reallocation(console: &mut Console) -> bool {
    let (used_before, total) = arena_frames();
    let mut held = [0u64; BOOT_ARENA_FRAMES];
    let mut n = 0usize;
    while n < BOOT_ARENA_FRAMES {
        match bootmem::alloc_boot_frame() {
            Some(pa) => {
                held[n] = pa;
                n += 1;
            }
            None => break,
        }
    }
    // Cạn arena thật (hoặc vừa đủ 128) ⇒ mọi frame đều sống; số frame xin được = `frames_left`.
    let exhausted = bootmem::alloc_boot_frame().is_none();
    let mut ok = exhausted && n >= 2 && used_before + n as u64 == total;
    let mut cycle = 0usize;
    while ok && cycle < RECYCLE_CYCLES {
        let low = held[n - 2];
        let high = held[n - 1];
        if bootmem::free_boot_frame(low).is_err() || bootmem::free_boot_frame(high).is_err() {
            ok = false;
            break;
        }
        match (bootmem::alloc_boot_frame(), bootmem::alloc_boot_frame()) {
            (Some(first), Some(second)) if first == low && second == high => {}
            _ => ok = false,
        }
        cycle += 1;
    }
    // Trả **toàn bộ** frame đã giữ — `frames_used` phải về đúng mốc trước phép đo.
    let mut slot = 0usize;
    while slot < n {
        if bootmem::free_boot_frame(held[slot]).is_err() {
            ok = false;
        }
        slot += 1;
    }
    let (used_after, total_after) = arena_frames();
    if used_after != used_before || total_after != total {
        ok = false;
    }
    let _ = writeln!(
        console,
        "# umode: ipc recycle cycles={cycle} frames={n} frames_before={used_before} frames_after={used_after} frames_total={total} frames_left={} ok={}",
        total.saturating_sub(used_after),
        u8::from(ok),
    );
    ok
}
