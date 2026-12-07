// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test **host** cho đường `syscall`/`sysret` x86_64 — **KT-417c**.
//!
//! ```text
//! cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-plat-x86_64 --test syscall_fast
//! ```
//!
//! Kỳ vọng là **giá trị tuyệt đối viết tay** lấy từ Intel SDM, **không** lấy hằng của crate để
//! so với chính nó:
//!
//! * Vol 2B "SYSCALL": `CS ← STAR[47:32]`, `RIP ← LSTAR`, `R11 ← RFLAGS`, `RCX ← RIP kế tiếp`;
//! * Vol 2B "SYSRET": `CS ← STAR[63:48] + 16`, `SS ← STAR[63:48] + 8` (cộng cứng), rồi `| RPL 3`
//!   khi trả về CPL3;
//! * Vol 3A §2.5 "Control Registers"/Vol 4 `IA32_FMASK`: `RFLAGS &= ~FMASK` khi vào kernel;
//! * Vol 4 `IA32_EFER`: bit 0 = `SCE`, bit 8 = `LME`, bit 11 = `NXE`.
//!
//! Đây là các bất biến **không** cần QEMU: chúng bắt lỗi "đảo GDT mà vẫn sai" và "ghi `EFER`
//! bằng hằng số làm mất `NXE`" trước khi tốn một lượt boot.

#![allow(clippy::assertions_on_constants)]

use core::mem::{align_of, size_of};

use vifast_plat_x86_64::asm::halt_code;
use vifast_plat_x86_64::control::{EFER_LME, EFER_NXE, EFER_SCE};
use vifast_plat_x86_64::gdt::{
    INDEX_USER_CODE, INDEX_USER_DATA, RPL_USER, SELECTOR_KERNEL_CODE, SELECTOR_KERNEL_DATA,
    SELECTOR_USER_CODE, SELECTOR_USER_DATA,
};
use vifast_plat_x86_64::smp::MAX_HARTS;
use vifast_plat_x86_64::syscall_fast::USER_GS_BASE;
use vifast_plat_x86_64::syscall_fast::{
    efer_ok, efer_with_sce, fmask_ok, fmask_value, gs_scratch, is_canonical, kernel_stack,
    msr_plan, set_kernel_stack, star_value, sysret_cs, sysret_ss, user_rsp, MsrPlan, GS_OFF_RSP0,
    GS_OFF_USER_RSP, GS_SCRATCH_WORDS, RFLAGS_AC, RFLAGS_DF, RFLAGS_IF, RFLAGS_NT, RFLAGS_TF,
    SYSCALL_FAST_VEC,
};
use vifast_plat_x86_64::umode::{USER_CS, USER_SS};

/// **Thứ tự `planned`** (D2-242 nhóm 5): user **data** đứng ngay **trước** user code — điều kiện
/// duy nhất để công thức cứng của `SYSRET` trỏ đúng cặp selector.
#[test]
fn gdt_planned_order_is_what_sysret_needs() {
    // Giá trị tuyệt đối, không lấy từ hằng của crate.
    assert_eq!(INDEX_USER_DATA, 3, "user data = entry 3");
    assert_eq!(INDEX_USER_CODE, 4, "user code = entry 4");
    assert!(
        INDEX_USER_CODE == INDEX_USER_DATA + 1,
        "SYSRET cộng cứng +16/+8 ⇒ user code phải là entry NGAY SAU user data"
    );
    assert_eq!(SELECTOR_USER_DATA, 0x18);
    assert_eq!(SELECTOR_USER_CODE, 0x20);
    assert_eq!(SELECTOR_KERNEL_CODE, 0x08);
    assert_eq!(SELECTOR_KERNEL_DATA, 0x10);
    assert_eq!(RPL_USER, 3);
}

/// `STAR` phải là `[63:48] = 0x10` (kernel data), `[47:32] = 0x08` (kernel code) — hai trường
/// **còn lại** của `STAR` (`[31:0]`, `[15:0]` của `SYSCALL` 32-bit) không dùng ở long mode.
#[test]
fn star_literal_geometry() {
    assert_eq!(
        star_value(),
        0x0010_0008_0000_0000,
        "STAR = (kernel_data << 48) | (kernel_code << 32)"
    );
    assert_eq!((star_value() >> 48) & 0xFFFF, 0x10);
    assert_eq!((star_value() >> 32) & 0xFFFF, 0x08);
}

/// Công thức **cứng** của `SYSRET`, áp lên `STAR` **của chính crate** ⇒ phải ra đúng selector
/// ring 3 mà `# umode: iretq` công bố. Đây là ca bắt lỗi "đảo GDT rồi vẫn lệch".
#[test]
fn sysret_formula_matches_user_selectors() {
    let base = (star_value() >> 48) & 0xFFFF;
    assert_eq!(base + 16, 0x20, "SYSRET: CS = STAR[63:48] + 16");
    assert_eq!(base + 8, 0x18, "SYSRET: SS = STAR[63:48] + 8");
    assert_eq!(sysret_cs(), 0x23, "CS thật = 0x20 | RPL 3");
    assert_eq!(sysret_ss(), 0x1B, "SS thật = 0x18 | RPL 3");
    assert_eq!(sysret_cs(), USER_CS, "khớp USER_CS của # umode: iretq");
    assert_eq!(sysret_ss(), USER_SS, "khớp USER_SS");
    assert_eq!(sysret_cs() & 3, 3, "RPL 3");
    assert_eq!(sysret_ss() & 3, 3, "RPL 3");
    // Nghịch đảo: nếu ai đảo GDT về hình học CŨ thì công thức **không** còn khớp USER_CS — test
    // này phải đỏ, không được im lặng.
    assert_ne!(sysret_cs(), 0x1B, "0x1B là user data sau KT-417c");
}

/// `FMASK` **phải** xoá `AC` (SMAP), `IF` (ngắt tắt khi vào kernel), `TF` (không single-step),
/// `DF` (hướng chuỗi), `NT` (không task-switch nối). `AC` là bit **bắt buộc** — thiếu nó thì
/// ring 3 đặt `AC = 1` là vô hiệu hoá mọi `stac`/`clac`.
#[test]
fn fmask_must_clear_ac() {
    let mask = fmask_value();
    assert_eq!(mask & RFLAGS_AC, RFLAGS_AC, "FMASK phải có bit AC (18)");
    assert_eq!(RFLAGS_AC, 1 << 18);
    assert_eq!(mask & RFLAGS_IF, RFLAGS_IF, "FMASK phải có IF");
    assert_eq!(mask & RFLAGS_TF, RFLAGS_TF, "FMASK phải có TF");
    assert_eq!(mask & RFLAGS_DF, RFLAGS_DF, "FMASK phải có DF");
    assert_eq!(mask & RFLAGS_NT, RFLAGS_NT, "FMASK phải có NT");
    assert!(fmask_ok(mask), "fmask_ok phải chấp nhận giá trị đúng");
    // Ca âm: thiếu AC ⇒ `fmask_ok` sai (chứng minh hàm kiểm có răng).
    assert!(!fmask_ok(mask & !RFLAGS_AC));
    assert!(!fmask_ok(0));
}

/// `EFER` phải **đọc-sửa-ghi**: bật `SCE` mà **giữ** `LME` (bit 8) và `NXE` (bit 11).
///
/// Ghi `mov efer, imm` làm mất `NXE` ⇒ mọi PTE có bit 63 thành reserved ⇒ `wx_probe`/`#PF` đỏ.
#[test]
fn efer_write_keeps_lme_and_nxe() {
    assert_eq!(EFER_SCE, 1);
    assert_eq!(EFER_LME, 1 << 8);
    assert_eq!(EFER_NXE, 1 << 11);

    // Trạng thái thật của ảnh trước KT-417c: `LME | NXE` = 0x900, `SCE = 0`.
    let before = EFER_LME | EFER_NXE;
    let after = efer_with_sce(before);
    assert_eq!(after, 0x901, "0x900 | SCE(1)");
    assert_eq!(after & EFER_LME, EFER_LME, "LME phải còn");
    assert_eq!(after & EFER_NXE, EFER_NXE, "NXE phải còn");
    assert_eq!(after & EFER_SCE, EFER_SCE, "SCE phải bật");
    assert!(efer_ok(after));

    // `LMA` (bit 10, chỉ đọc) không được bị hàm này xoá.
    let with_lma = before | (1 << 10);
    assert_eq!(efer_with_sce(with_lma) & (1 << 10), 1 << 10);

    // Ca âm: mất NXE hoặc mất SCE ⇒ `efer_ok` sai.
    assert!(!efer_ok(after & !EFER_NXE), "mất NXE phải bị từ chối");
    assert!(!efer_ok(after & !EFER_SCE), "mất SCE phải bị từ chối");
    assert!(!efer_ok(0));
}

/// GS scratch: **mỗi hart một vùng riêng**, 8-byte aligned, đủ chỗ cho hai ô (`rsp0` + `RSP`
/// user). `swapgs` đưa `GS.base` về đây; stub đọc `gs:[0]`/`gs:[8]` nên offset là hợp đồng.
#[test]
fn gs_scratch_per_hart_distinct_and_aligned() {
    assert_eq!(GS_OFF_RSP0, 0);
    assert_eq!(GS_OFF_USER_RSP, 8);
    assert!(GS_SCRATCH_WORDS * 8 >= 16, "phải đủ hai ô u64");
    assert_eq!(size_of::<u64>(), 8);
    assert!(align_of::<u64>() >= 8, "atomic u64 phải 8-byte aligned");

    let mut seen = [0u64; MAX_HARTS];
    for (hart, slot) in seen.iter_mut().enumerate() {
        *slot = gs_scratch(hart);
        assert_ne!(*slot, 0, "hart {hart} phải có vùng scratch");
        assert_eq!(
            *slot % 8,
            0,
            "hart {hart}: vùng scratch phải 8-byte aligned"
        );
    }
    // Rời nhau **và** cách nhau đủ một dòng (`GS_SCRATCH_WORDS` u64) — không hart nào ghi vào
    // vùng của hart khác.
    for hart in 0..MAX_HARTS {
        for other in (hart + 1)..MAX_HARTS {
            let d = seen[other].abs_diff(seen[hart]);
            assert!(
                d >= (GS_SCRATCH_WORDS * 8) as u64,
                "hart {hart}/hart {other} chồng vùng scratch (Δ={d})"
            );
        }
    }
}

/// `rsp0` (stack kernel cho `syscall`) là **per-hart**: ghi hart này không đổi hart khác, đọc lại
/// đúng giá trị đã ghi. Đây là bất biến mà `int 0x80` lấy từ `TSS.RSP0` nhưng `syscall` **không**
/// có — thiếu nó là kernel chạy trên stack user.
#[test]
fn kernel_stack_is_per_hart() {
    // `kernel_stack` là trạng thái **toàn cục** của crate; test này sở hữu hai slot đầu và ghi
    // giá trị đánh dấu riêng để không phụ thuộc thứ tự chạy của test khác.
    set_kernel_stack(0, 0xAAAA_0000);
    set_kernel_stack(1, 0xBBBB_0000);
    assert_eq!(kernel_stack(0), 0xAAAA_0000);
    assert_eq!(kernel_stack(1), 0xBBBB_0000);
    assert_ne!(
        kernel_stack(0),
        kernel_stack(1),
        "hai hart phải có hai stack khác nhau"
    );
    // Ngoài `MAX_HARTS` ⇒ 0 (không panic, không đọc rác).
    assert_eq!(kernel_stack(MAX_HARTS), 0);
    assert_eq!(user_rsp(MAX_HARTS), 0);
    // `user_rsp` khởi đầu bằng 0 (chưa lần nào vào bằng `syscall`).
    assert_eq!(user_rsp(0), 0, "chưa vào bằng syscall thì RSP user phải 0");
}

/// Dấu đường vào `SYSCALL_FAST_VEC` **không** được trùng một vector hợp lệ (0..255) — nếu trùng,
/// handler sẽ nhận nhầm `int 0x80`/exception thành `syscall`.
#[test]
fn fast_vec_marker_is_not_a_real_vector() {
    assert_eq!(SYSCALL_FAST_VEC, 0x100);
    assert!(SYSCALL_FAST_VEC > 0xFF, "vector x86 chỉ 0..255");
    assert_ne!(SYSCALL_FAST_VEC, 0x80, "0x80 là int 0x80");
}

// =============================================================================================
// Bất biến 1 — cặp `swapgs` của stub `syscall`: đúng một lần vào / một lần ra (audit G10)
// =============================================================================================
//
// Trước `KT-408f`, bất biến này **không** có phép kiểm nào trong tệp này (và audit G10 ghi "0
// test host nào đọc `asm/syscall.rs`"); bất biến 1 là bất biến **nặng nhất** của đường `syscall`:
// lệch cặp ⇒ kernel dùng `gs:[0]`/`gs:[8]` của người khác hoặc `mov gs:[8], rsp` ghi vào VA 8.
//
// Kiểm ở đây **đọc mã asm thật** (`include_str!`) nên không thể lệch với stub: đổi stub mà quên
// cặp `swapgs`/thứ tự ⇒ test ĐỎ. Hàm `swapgs_pair_reason` là bộ kiểm **thuần** để chính test
// chứng minh nó có răng: mỗi đột biến văn bản của mã thật phải cho **lý do** tương ứng.

/// Lý do ĐỎ của bất biến 1 cho một **thân stub** `syscall`; `None` ⇔ cặp `swapgs` đúng.
///
/// Hợp đồng (SDM Vol 2A "SWAPGS" + mô hình GS của [`vifast_plat_x86_64::syscall_fast`]):
/// * **đúng hai** lệnh `swapgs` trong thân stub;
/// * `swapgs` **vào** đứng trước **mọi** truy cập `gs:[…]` (stub chỉ đọc/ghi được scratch **sau**
///   `swapgs`; trước đó `gs:` là của ring 3);
/// * `swapgs` **ra** đứng **sau** mọi truy cập `gs:[…]` (đọc `RSP` user khi `GS.base` còn là
///   scratch) và **trước** `sysretq` (sau `sysretq` là CPL3, `swapgs` sẽ `#GP`).
fn swapgs_pair_reason(src: &str) -> Option<&'static str> {
    let start = src.find("vifast_isr_syscall_fast:")?;
    let body: Vec<&str> = src[start..]
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect();
    let mut swaps = Vec::new();
    let mut gs_uses = Vec::new();
    let mut sysret = None;
    for (i, line) in body.iter().enumerate() {
        if line.contains("\"swapgs\"") {
            swaps.push(i);
        }
        if line.contains("gs:[") {
            gs_uses.push(i);
        }
        if sysret.is_none() && line.contains("\"sysretq\"") {
            sysret = Some(i);
        }
    }
    if swaps.len() != 2 {
        return Some("stub `syscall` phải có đúng hai `swapgs` (một vào, một ra)");
    }
    let Some(sysret) = sysret else {
        return Some("stub `syscall` thiếu `sysretq`");
    };
    if gs_uses.is_empty() {
        return Some("stub `syscall` không chạm `gs:[…]` — không còn là cửa GS scratch");
    }
    if swaps[0] > gs_uses[0] {
        return Some("`swapgs` vào phải đứng TRƯỚC lần chạm `gs:[…]` đầu tiên");
    }
    if swaps[1] < *gs_uses.last().unwrap() {
        return Some("`swapgs` ra phải đứng SAU lần chạm `gs:[…]` cuối cùng");
    }
    if swaps[1] > sysret {
        return Some("`swapgs` ra phải đứng TRƯỚC `sysretq`");
    }
    None
}

#[test]
fn fast_stub_swapgs_pair_brackets_gs_access() {
    let src = include_str!("../src/asm/syscall.rs");
    assert_eq!(
        swapgs_pair_reason(src),
        None,
        "cặp `swapgs` của stub `syscall` sai: {:?}",
        swapgs_pair_reason(src)
    );
}

/// **Ca âm đỏ-trước** cho bất biến 1: mỗi đột biến **văn bản của chính mã thật** phải bị bắt
/// **đúng lý do**. Nếu một đột biến vẫn xanh ⇒ bộ kiểm là dấu cao su (đúng kiểu lỗi G10).
#[test]
fn fast_stub_swapgs_pair_mutations_are_caught() {
    let src = include_str!("../src/asm/syscall.rs");

    // (a) bỏ `swapgs` vào (chỉ lần xuất hiện đầu) ⇒ còn 1.
    let one = src.replacen("\"swapgs\",", "\"nop\",", 1);
    let r = swapgs_pair_reason(&one).expect("bỏ một `swapgs` mà vẫn xanh");
    assert!(r.contains("đúng hai `swapgs`"), "lý do sai: {r}");

    // (b) giữ đủ 2 nhưng **dời** `swapgs` vào xuống sau `gs:[…]`: thay entry bằng nop rồi thêm
    //     một `swapgs` ngay trước `sysretq` ⇒ cặp sai thứ tự, số lệnh vẫn 2.
    let mut late = src.replacen("\"swapgs\",", "\"nop\",", 1);
    late = late.replacen("\"sysretq\",", "\"swapgs\",\n    \"sysretq\",", 1);
    let r = swapgs_pair_reason(&late).expect("`swapgs` vào đặt sau `gs:[…]` mà vẫn xanh");
    assert!(
        r.contains("TRƯỚC lần chạm `gs:[…]` đầu tiên"),
        "lý do sai: {r}"
    );

    // (c) bỏ `swapgs` ra (lần xuất hiện thứ hai) ⇒ 1 lệnh.
    let mut no_out = src.replacen("\"swapgs\",", "\"nop\",", 1);
    no_out = no_out.replacen("\"swapgs\",", "\"nop\",", 1);
    let r = swapgs_pair_reason(&no_out).expect("bỏ `swapgs` ra mà vẫn xanh");
    assert!(r.contains("đúng hai `swapgs`"), "lý do sai: {r}");

    // (d) thêm `swapgs` thứ ba ⇒ 3 lệnh.
    let three = src.replacen("\"sysretq\",", "\"swapgs\",\n    \"sysretq\",", 1);
    let r = swapgs_pair_reason(&three).expect("thừa một `swapgs` mà vẫn xanh");
    assert!(r.contains("đúng hai `swapgs`"), "lý do sai: {r}");
}

// =============================================================================================
// Bất biến 5 — MSR là **per-hart** (`init` phải chạy trên mỗi hart) (audit G10)
// =============================================================================================
//
// Trước `KT-408f` bất biến này **không** có phép kiểm: `init`/`readback` là `unimplemented!()`
// trên host và log `# syscall: msr` chỉ đọc hart hiện tại. `KT-408f` tách **quyết định giá trị**
// (`msr_plan`) khỏi **ghi MSR** (`init`) để test host đối chiếu **từng hart**.

#[test]
fn msr_plan_is_per_hart_and_keeps_lstar_canonical() {
    // `LSTAR` phải là địa chỉ **canonical** (SDM Vol 2B: `SYSRET`/`SYSCALL` không canonical ⇒
    // `#GP`); pin ở host để lỗi chỉ lộ khi boot không còn là lỗi duy nhất bắt được.
    const LSTAR: u64 = 0x0000_0000_0010_0000;
    assert!(is_canonical(LSTAR), "LSTAR của ảnh phải canonical");
    assert!(
        is_canonical(0x0000_7fff_ffff_ffff),
        "nửa thấp tới hết 47 bit"
    );
    assert!(is_canonical(0xffff_8000_0000_0000), "nửa cao canonical");
    // Ca âm: bit 47 = 1 nhưng bit 63..48 = 0 (không canonical) và ngược lại.
    assert!(!is_canonical(0x0000_8000_0000_0000));
    assert!(!is_canonical(0x0000_ffff_ffff_ffff));
    assert!(!is_canonical(0xffff_0000_0000_0000));

    let mut kernel_bases = Vec::new();
    let mut rsp0s = Vec::new();
    for hart in 0..MAX_HARTS {
        let rsp0 = 0x8000_0000 + (hart as u64) * 0x1000;
        let plan = msr_plan(hart, rsp0, LSTAR);
        assert_eq!(
            plan.gs_base, USER_GS_BASE,
            "hart {hart}: GS.base của ring 3"
        );
        assert_eq!(
            plan.kernel_gs_base,
            gs_scratch(hart),
            "hart {hart}: KERNEL_GS_BASE phải là scratch CỦA HART NÀY"
        );
        assert_ne!(
            plan.kernel_gs_base, plan.gs_base,
            "hart {hart}: hai ô MSR phải khác nhau (nếu bằng, `swapgs` không đổi gì)"
        );
        assert_eq!(
            plan.star,
            star_value(),
            "hart {hart}: STAR dùng chung công thức"
        );
        assert_eq!(plan.fmask, fmask_value(), "hart {hart}: FMASK dùng chung");
        assert_eq!(plan.rsp0, rsp0, "hart {hart}: RSP0 phải của chính hart này");
        assert_eq!(plan.lstar, LSTAR, "hart {hart}: LSTAR truyền nguyên");
        kernel_bases.push(plan.kernel_gs_base);
        rsp0s.push(plan.rsp0);
    }
    // Không hart nào dùng chung scratch/stack của hart khác (lỗi `-smp 4` hỏng ngay lần đầu).
    for i in 0..MAX_HARTS {
        for j in (i + 1)..MAX_HARTS {
            assert_ne!(
                kernel_bases[i], kernel_bases[j],
                "hart {i}/hart {j} dùng chung KERNEL_GS_BASE"
            );
            assert_ne!(rsp0s[i], rsp0s[j], "hart {i}/hart {j} dùng chung RSP0");
        }
    }
}

/// Mô hình **bảng MSR per-hart**: mỗi hart có ô riêng; `readback()` chỉ đọc **hart hiện tại**, nên
/// "hart khác đã `init` chưa" không thể suy từ một lần đọc ⇒ phải có phép kiểm theo **bảng**.
///
/// Ca âm (đỏ-trước) mô phỏng đúng lỗi mà bất biến 5 cấm: chỉ BSP gọi `init` ⇒ `syscall` trên hart
/// phụ `#UD` (SDM: `SCE`/`STAR`/`LSTAR` là MSR **per-hart**, giá trị của BSP **không** áp cho AP).
#[test]
fn every_hart_must_be_initialised() {
    // Trạng thái MSR của một hart = plan đã ghi (None = chưa `init`).
    fn init_hart(table: &mut [Option<MsrPlan>], hart: usize, rsp0: u64, lstar: u64) {
        table[hart] = Some(msr_plan(hart, rsp0, lstar));
    }
    fn hart_ready(table: &[Option<MsrPlan>], hart: usize) -> bool {
        match table[hart] {
            // "Sẵn sàng" = đã init **và** trỏ đúng scratch/RSP0 của chính hart đó.
            Some(p) => p.kernel_gs_base == gs_scratch(hart) && p.rsp0 != 0,
            None => false,
        }
    }

    const LSTAR: u64 = 0x0000_0000_0010_0000;
    let mut table: [Option<MsrPlan>; MAX_HARTS] = [None; MAX_HARTS];
    // Ca âm 1: chỉ BSP (`hart 0`) init ⇒ AP chưa sẵn sàng.
    init_hart(&mut table, 0, 0x8000_0000, LSTAR);
    assert!(hart_ready(&table, 0), "BSP đã init phải sẵn sàng");
    assert!(
        !hart_ready(&table, 1),
        "AP chưa init mà báo sẵn sàng — `syscall` trên hart phụ sẽ #UD"
    );

    // Ca dương: init **mọi** hart ⇒ tất cả sẵn sàng.
    for hart in 0..MAX_HARTS {
        init_hart(
            &mut table,
            hart,
            0x8000_0000 + (hart as u64) * 0x1000,
            LSTAR,
        );
    }
    for hart in 0..MAX_HARTS {
        assert!(
            hart_ready(&table, hart),
            "hart {hart} phải sẵn sàng sau init"
        );
    }

    // Ca âm 2: ghi plan của hart 0 cho **mọi** hart (lỗi "một scratch cho mọi hart") ⇒ AP đỏ.
    let mut wrong: [Option<MsrPlan>; MAX_HARTS] = [None; MAX_HARTS];
    for slot in wrong.iter_mut() {
        *slot = Some(msr_plan(0, 0x8000_0000, LSTAR));
    }
    assert!(
        !hart_ready(&wrong, 1),
        "AP dùng KERNEL_GS_BASE của BSP mà vẫn báo sẵn sàng"
    );

    // Chống revert ở tầng mã `kbin` (crate không host-testable): **cả** BSP (umode) **và** AP
    // (smp) phải gọi `syscall_fast::init`. Thiếu một trong hai ⇒ bất biến 5 không còn đúng.
    let umode = include_str!("../../vifast-kbin-x86_64/src/umode.rs");
    assert!(
        umode.contains("syscall_fast::init(0"),
        "BSP phải gọi syscall_fast::init(0, …) trước `iretq` đầu tiên"
    );
    let smp = include_str!("../../vifast-kbin-x86_64/src/smp.rs");
    assert!(
        smp.contains("syscall_fast::init(hart"),
        "mỗi AP phải gọi syscall_fast::init(hart, …) khi lên (MSR là per-hart)"
    );
}

/// **NIT-13** — bảng mã `halt` một mã một nghĩa (trước `KT-408f`, `halt(6)` mang ba nghĩa).
#[test]
fn halt_codes_have_one_meaning_each() {
    let codes = [
        halt_code::CLEAN,
        halt_code::PANIC,
        halt_code::BAD_STATE,
        halt_code::CORE_OP_FAILED,
        halt_code::RESUME_ENTRY,
        halt_code::GS_PAIR_BEFORE_IRETQ,
        halt_code::GS_PAIR_AT_ENTRY,
        halt_code::RESUME_RIP_WINDOW,
        halt_code::FRAME_OUTSIDE_RSP0,
        halt_code::UART_RX_NOT_READY,
    ];
    for i in 0..codes.len() {
        for j in (i + 1)..codes.len() {
            assert_ne!(
                codes[i], codes[j],
                "mã halt trùng nhau giữa mục {i} và {j} của bảng"
            );
        }
    }
    // `CLEAN = 0` là hợp đồng của `asm::halt` (mã 0 ⇒ ACPI shutdown ⇒ runner thấy rc=0).
    assert_eq!(halt_code::CLEAN, 0);
    // Giữ ổn định các mã đã xuất hiện trong log/kinh nghiệm đọc log của KT-417c.
    assert_eq!(halt_code::GS_PAIR_AT_ENTRY, 6);
    assert_eq!(halt_code::GS_PAIR_BEFORE_IRETQ, 5);
    // Chống hồi quy va chạm: UART RX không được quay lại mã của cặp GS.
    let shell = include_str!("../../vifast-kbin-x86_64/src/shellpath.rs");
    assert!(
        shell.contains("halt_code::UART_RX_NOT_READY"),
        "shellpath phải dùng halt_code::UART_RX_NOT_READY (không dùng mã 6 của cặp GS)"
    );
    assert!(
        !shell.contains("asm::halt(6)"),
        "shellpath không được quay lại `asm::halt(6)` (trùng nghĩa với cặp GS)"
    );
}
