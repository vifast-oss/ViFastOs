// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test **host** cho hotfix audit `KT-417c` — X1 (bố cục frame cửa `syscall`) + X2 (cặp `swapgs`
//! phải khép ở **mọi** đường rời kernel về user) + X3 (đo "đã vào từ CPL3" ở cửa nhanh bằng RIP).
//!
//! ```text
//! cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-plat-x86_64 --test syscall_frame_gs
//! ```
//!
//! # Vì sao test này tồn tại
//!
//! Audit W8b (`/tmp/audits/code-audit.md` §X1/§X2/§X3) chỉ ra ba lỗi **không** cổng nào bắt:
//!
//! 1. **X1** — frame cửa `syscall` **136 B** (`err` + `vector` + 15 GPR) nhưng handler nhánh
//!    `Switched` ghi `frame + SYSCALL_FRAME_RIP` = `frame + 136` cho **cả hai** cửa ⇒ trên cửa
//!    nhanh đó **không** phải một ô của frame mà **đúng** `rsp0` = đỉnh `__syscall_stack`, tức
//!    8 B đầu của `__ist1_stacks` (stack `#DF` hart 0 — `kbin/bootasm.rs` đặt hai mảng **cùng VA
//!    liền nhau**). Bản vá: `resume_rip_offset(via_syscall)` trả ô `RCX` (104) cho cửa nhanh — ô
//!    **có thật** mà `sysretq` đọc lại — và ô `RIP` (136) chỉ dùng cho `int 0x80`.
//! 2. **X2** — cặp `swapgs` chỉ nằm trong thân stub `syscall`; đường `Exit` (không quay lại đuôi
//!    stub) để `GS.base` lật **vĩnh viễn** ⇒ `syscall` kế tiếp `mov gs:[8], rsp` ghi vào VA 8 ⇒
//!    `#PF` CPL0 trên stack user (SMAP ⇒ `#DF`). Bản vá: `enter_user` — nơi **duy nhất** mọi
//!    `iretq` về CPL3 đi qua — chuẩn hoá cặp GS bằng **đúng một** `swapgs` **có điều kiện**.
//! 3. **X3** — `cs` của cửa nhanh là **hằng** `sysret_cs()` ⇒ `user=1` là tautology. Bản vá:
//!    cửa nhanh truyền sentinel [`SYSCALL_FAST_NO_CS`]; `user` suy từ **RIP đo được** (`RCX` do
//!    CPU ghi) nằm trong cửa sổ mã user.
//!
//! # Đỏ-trước (bằng chứng, `v2/agent/JOURNAL/kt417c-fix/`)
//!
//! * `red-frame-gs.log` — chạy **trước** bản vá: `fast_frame_resume_slot_must_be_inside_the_136_byte_frame`
//!   và `canary_at_rsp0_must_survive_the_resume_write` ĐỎ (ghi `frame+136` đè `rsp0`), và
//!   `enter_user_must_restore_gs_before_iretq` ĐỎ (`enter_user` chưa có `swapgs` nào).
//! * `red-check-syscall.log` — `check_syscall` của runner XANH với `cs`/`rip` giả (audit X3).

#![allow(clippy::assertions_on_constants)]

use vifast_plat_x86_64::syscall_fast::{
    gs_is_kernel, gs_scratch, needs_swap_before_user, user_gs_ok, user_gs_pair_ok_with,
    USER_GS_BASE,
};
use vifast_plat_x86_64::umode::{
    is_user_cs, resume_rip_offset, rip_in_loaded_user_code, user_from_entry, ELF_USER_WINDOW_BASE,
    ELF_USER_WINDOW_END, KERNEL_CS, SYSCALL_FAST_FRAME_BYTES, SYSCALL_FAST_NO_CS,
    SYSCALL_FRAME_ERROR, SYSCALL_FRAME_R10, SYSCALL_FRAME_R11, SYSCALL_FRAME_R12,
    SYSCALL_FRAME_R13, SYSCALL_FRAME_R14, SYSCALL_FRAME_R15, SYSCALL_FRAME_R8, SYSCALL_FRAME_R9,
    SYSCALL_FRAME_RAX, SYSCALL_FRAME_RBP, SYSCALL_FRAME_RBX, SYSCALL_FRAME_RCX, SYSCALL_FRAME_RDI,
    SYSCALL_FRAME_RDX, SYSCALL_FRAME_RIP, SYSCALL_FRAME_RSI, SYSCALL_FRAME_VECTOR, USER_CODE_BYTES,
    USER_CODE_VA, USER_CS, VSPACE_CODE_VA,
};

/// **Số byte frame của cửa `syscall`**, viết tay từ thân stub (`err` 8 + `vector` 8 + 15 GPR × 8
/// = 17 qword). Cố ý **không** lấy từ hằng của crate: đây là con số của **stub asm**, thứ mà
/// test phải đối chiếu.
const FAST_FRAME_BYTES: usize = 136;

/// Vùng scratch **giả lập** của hart 0 cho state machine `swapgs` (`gs_scratch` thật là địa chỉ
/// của `plat-x86_64`; test host chỉ cần một vùng 32 B phân biệt với `USER_GS_BASE = 0`).
const FAKE_KERNEL_GS: u64 = 0x0000_0000_0015_01a0;

/// Chuỗi `push` **dựng frame** trong stub `syscall` (từ nhãn tới `mov rbx, rsp`), bỏ comment.
///
/// **MINOR-8 (KT-417c)** — trước đây chỉ **đếm** `push`; đảo `push rax`/`push rcx` vẫn 17 lệnh
/// nên cả 6 test xanh trong khi handler đọc `nr` từ ô sai. Nay lấy **chuỗi** để so từng dòng với
/// bảng offset của frame (xem `fast_stub_push_sequence_matches_frame_offsets`).
fn stub_push_sequence() -> Vec<String> {
    let src = include_str!("../src/asm/syscall.rs");
    let start = src
        .find("vifast_isr_syscall_fast:")
        .expect("không thấy nhãn `vifast_isr_syscall_fast`");
    let body = &src[start..];
    let end = body
        .find("\"mov rbx, rsp\"")
        .expect("không thấy `mov rbx, rsp` (mốc hết phần dựng frame)");
    body[..end]
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .filter_map(|l| {
            let rest = l.trim_start().strip_prefix('"')?;
            let end = rest.find('"')?;
            let op = &rest[..end];
            op.starts_with("push ").then(|| op.to_string())
        })
        .collect()
}

/// Đếm `push` **dựng frame** trong stub `syscall` — dùng cho phép đối chiếu **chéo** với
/// `FAST_FRAME_BYTES` viết tay ở trên.
fn stub_frame_pushes() -> usize {
    stub_push_sequence().len()
}

/// Bảng **chuỗi `push` kỳ vọng** của stub `syscall`, đúng thứ tự thực thi (SDM: mỗi `push` giảm
/// `rsp` 8) — offset của ô trong frame = `(17 − 1 − chỉ số) × 8`.
///
/// Viết tay theo **bố cục frame** (không sinh từ mã) nên nó là phép kiểm độc lập: đổi thứ tự hai
/// `push` ⇒ test ĐỎ kèm chỉ số lệch.
const EXPECTED_PUSHES: [&str; 17] = [
    "push 0",
    "push {fast_vec}",
    "push rax",
    "push rcx",
    "push rdx",
    "push rbx",
    "push rbp",
    "push rsi",
    "push rdi",
    "push r8",
    "push r9",
    "push r10",
    "push r11",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
];

/// Bộ kiểm **thuần** cho thứ tự `push`: trả `Err((chỉ số, mô tả))` nếu lệch (để test tự chứng
/// minh nó có răng bằng các chuỗi đột biến).
fn push_sequence_reason(seq: &[String]) -> Result<(), (usize, &'static str)> {
    if seq.len() != EXPECTED_PUSHES.len() {
        return Err((seq.len(), "số `push` khác 17 — frame 136 B lệch"));
    }
    for (i, want) in EXPECTED_PUSHES.iter().enumerate() {
        if seq[i] != *want {
            return Err((i, "thứ tự `push` khác bảng frame"));
        }
    }
    Ok(())
}

// =============================================================================================
// X1 — frame 136 B: ô resume của cửa nhanh phải nằm trong frame thật
// =============================================================================================

/// **Đỏ-trước**: bản KT-417c dùng `SYSCALL_FRAME_RIP = 136` cho **cả hai** cửa ⇒ trên cửa nhanh
/// ghi **ngoài** frame (vào `rsp0`). Sau vá: cửa nhanh ghi ô `RCX` (104); ô `RIP` = 136 đúng
/// bằng `rsp0` là **cấm** cho cửa nhanh.
#[test]
fn fast_frame_resume_slot_must_be_inside_the_136_byte_frame() {
    // Hằng của crate == số byte stub thật đẩy == số viết tay (hai chiều, không tautology).
    assert_eq!(
        SYSCALL_FAST_FRAME_BYTES, FAST_FRAME_BYTES,
        "SYSCALL_FAST_FRAME_BYTES phải bằng số byte stub `syscall` đẩy (17 qword)"
    );
    let pushes = stub_frame_pushes();
    assert_eq!(pushes, 17, "stub `syscall` phải đẩy 17 qword dựng frame");
    assert_eq!(
        pushes * 8,
        FAST_FRAME_BYTES,
        "17 qword × 8 = {FAST_FRAME_BYTES} B"
    );

    // Ô handler ghi để resume của cửa nhanh phải **có thật** trong 136 B…
    let fast_off = resume_rip_offset(true);
    assert_eq!(
        fast_off, SYSCALL_FRAME_RCX,
        "cửa `syscall` resume qua `RCX` — ô mà `sysretq` đọc lại"
    );
    assert!(
        fast_off + 8 <= FAST_FRAME_BYTES,
        "ô resume cửa nhanh +{fast_off} nằm ngoài frame {FAST_FRAME_BYTES} B"
    );

    // …và ô `RIP` của `int 0x80` **đúng bằng** `rsp0` của cửa nhanh ⇒ tuyệt đối không dùng.
    assert_eq!(
        SYSCALL_FRAME_RIP, FAST_FRAME_BYTES,
        "ô RIP của int 0x80 đúng bằng rsp0 — dùng cho cửa nhanh là ghi vào __ist1_stacks"
    );
    assert_eq!(resume_rip_offset(false), SYSCALL_FRAME_RIP);
    // Bốn ô CPU đẩy còn lại cũng **chỉ** có ở frame `int 0x80` (176 B).
    for (name, off) in [
        ("CS", vifast_plat_x86_64::umode::SYSCALL_FRAME_CS),
        ("RFLAGS", vifast_plat_x86_64::umode::SYSCALL_FRAME_RFLAGS),
        ("RSP", vifast_plat_x86_64::umode::SYSCALL_FRAME_RSP),
        ("SS", vifast_plat_x86_64::umode::SYSCALL_FRAME_SS),
    ] {
        assert!(
            off >= FAST_FRAME_BYTES,
            "ô {name} (+{off}) không tồn tại trong frame 136 B của cửa nhanh"
        );
    }
}

/// Bố cục **thật** của bộ nhớ quanh frame: 136 B frame nằm sát dưới `rsp0`, và **ngay trên**
/// `rsp0` là đầu `__ist1_stacks` của hart 0 (`kbin/bootasm.rs`: `__syscall_stack` + `.align 4096`
/// ⇒ cùng VA liền nhau). Canary = 8 B đầu của stack `#DF`; ghi resume **cửa nhanh** không được
/// chạm nó. Đối chứng âm: nếu ai quay lại ghi ô `RIP` (offset 136) thì canary **phải** bị đè —
/// nếu không, canary đặt sai chỗ và test này là dấu cao su.
#[test]
fn canary_at_rsp0_must_survive_the_resume_write() {
    const CANARY: u64 = 0x0000_1571_c0de;
    let entry = VSPACE_CODE_VA + 0x40;

    // (1) Hành vi **sau vá**: ghi ô resume của cửa nhanh (RCX).
    let mut mem = [0u8; FAST_FRAME_BYTES + 8];
    mem[FAST_FRAME_BYTES..].copy_from_slice(&CANARY.to_le_bytes());
    let off = resume_rip_offset(true);
    mem[off..off + 8].copy_from_slice(&entry.to_le_bytes());
    let canary = u64::from_le_bytes(mem[FAST_FRAME_BYTES..].try_into().unwrap());
    assert_eq!(
        canary, CANARY,
        "ghi frame+{off} (ô RCX) không được chạm 8 B đầu `__ist1_stacks` (rsp0)"
    );

    // (2) Đối chứng âm: đúng lỗi X1 (ghi `frame + SYSCALL_FRAME_RIP` = +136) **phải** đè canary.
    let mut bug = [0u8; FAST_FRAME_BYTES + 8];
    bug[FAST_FRAME_BYTES..].copy_from_slice(&CANARY.to_le_bytes());
    bug[SYSCALL_FRAME_RIP..SYSCALL_FRAME_RIP + 8].copy_from_slice(&entry.to_le_bytes());
    let bug_canary = u64::from_le_bytes(bug[FAST_FRAME_BYTES..].try_into().unwrap());
    assert_ne!(
        bug_canary, CANARY,
        "đối chứng âm: ghi frame+{SYSCALL_FRAME_RIP} phải đè canary (nếu không, canary sai chỗ)"
    );
}

/// **MINOR-8** — thứ tự `push` của stub phải khớp **từng ô** của frame, không chỉ **số** lệnh.
///
/// Kịch bản của review: đảo `push rax` ↔ `push rcx` (vẫn 17 `push`) ⇒ handler đọc `nr` từ ô
/// `RCX`; chỉ QEMU TAP 12/13 bắt được (và chỉ khi boot). Nay test host bắt ngay.
#[test]
fn fast_stub_push_sequence_matches_frame_offsets() {
    let seq = stub_push_sequence();
    assert_eq!(
        push_sequence_reason(&seq),
        Ok(()),
        "thứ tự `push` của stub `syscall` lệch bảng frame: {seq:?}"
    );

    // Mỗi `push` tại chỉ số `i` ghi vào ô `(16 − i) × 8`; ô cuối (r15) = 0, ô đầu (err) = 128.
    // Đối chiếu **hằng của crate** với chỉ số trong bảng viết tay ⇒ hai nguồn độc lập.
    let gpr_by_index: [(&str, usize); 15] = [
        ("push rax", SYSCALL_FRAME_RAX),
        ("push rcx", SYSCALL_FRAME_RCX),
        ("push rdx", SYSCALL_FRAME_RDX),
        ("push rbx", SYSCALL_FRAME_RBX),
        ("push rbp", SYSCALL_FRAME_RBP),
        ("push rsi", SYSCALL_FRAME_RSI),
        ("push rdi", SYSCALL_FRAME_RDI),
        ("push r8", SYSCALL_FRAME_R8),
        ("push r9", SYSCALL_FRAME_R9),
        ("push r10", SYSCALL_FRAME_R10),
        ("push r11", SYSCALL_FRAME_R11),
        ("push r12", SYSCALL_FRAME_R12),
        ("push r13", SYSCALL_FRAME_R13),
        ("push r14", SYSCALL_FRAME_R14),
        ("push r15", SYSCALL_FRAME_R15),
    ];
    for (i, (name, off)) in gpr_by_index.iter().enumerate() {
        // `i` = 0 là `push rax` ⇒ chỉ số trong chuỗi là `2 + i` (sau `push 0`, `push vector`).
        let seq_index = 2 + i;
        assert_eq!(
            seq[seq_index], *name,
            "ô thứ {i} của frame phải do '{name}' đẩy"
        );
        assert_eq!(
            *off,
            (16 - seq_index) * 8,
            "'{name}' phải nằm ở offset ({{16}} − {seq_index}) × 8"
        );
    }
    assert_eq!(SYSCALL_FRAME_ERROR, 128, "err ở đỉnh frame (đẩy đầu tiên)");
    assert_eq!(SYSCALL_FRAME_VECTOR, 120, "vector ngay dưới err");

    // **Ca âm đỏ-trước**: hai đột biến (đảo chỗ, bỏ một `push`) **phải** bị bắt.
    let mut swapped = seq.clone();
    swapped.swap(2, 3); // rax ↔ rcx — đúng kịch bản review
    match push_sequence_reason(&swapped) {
        Err((i, why)) => {
            assert_eq!(i, 2, "phải báo lệch từ ô thứ 2 (rax)");
            assert!(why.contains("thứ tự"), "lý do sai: {why}");
        }
        Ok(()) => panic!("đảo push rax/push rcx mà bộ kiểm vẫn xanh"),
    }
    let mut short = seq.clone();
    short.remove(5);
    match push_sequence_reason(&short) {
        Err((n, why)) => {
            assert_eq!(n, 16, "phải báo 16 `push`");
            assert!(why.contains("17"), "lý do sai: {why}");
        }
        Ok(()) => panic!("bỏ một `push` mà bộ kiểm vẫn xanh"),
    }
}

// =============================================================================================
// X2 — cặp `swapgs` phải khép ở mọi đường về user
// =============================================================================================

/// Lọc **dòng mã** (bỏ comment) để đếm lệnh thật, không đếm chữ trong bình luận.
fn code_lines(src: &str) -> Vec<&str> {
    src.lines()
        .filter(|l| {
            let t = l.trim_start();
            !(t.starts_with("//") || t.starts_with("//!"))
        })
        .collect()
}

/// `enter_user` là **nơi duy nhất** `iretq` về CPL3 (đường `Exit` → `start_core_phase` → đây,
/// đường `shell`, đường pha core). Nếu nó không khép cặp `swapgs` thì `GS.base` ở lại scratch
/// của kernel ⇒ `syscall` kế tiếp `mov gs:[8], rsp` ghi vào **VA 8** ⇒ `#PF` CPL0 **trên stack
/// user** (SMAP ⇒ `#DF`).
#[test]
fn enter_user_must_restore_gs_before_iretq() {
    let src = include_str!("../src/asm/trap.rs");
    let start = src
        .find("pub fn enter_user(entry")
        .expect("không thấy `pub fn enter_user` trong asm/trap.rs");
    let rest = &src[start..];
    let end = rest
        .find("Stub host của [`enter_user`]")
        .unwrap_or(rest.len());
    let body = code_lines(&rest[..end]);

    let swaps: Vec<usize> = body
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains("\"swapgs\""))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        swaps.len(),
        1,
        "`enter_user` phải có **đúng một** `swapgs` (đường Exit/suspend-resume không đi qua đuôi stub); thấy {}",
        swaps.len()
    );
    let iret = body
        .iter()
        .position(|l| l.contains("\"iretq\""))
        .expect("không thấy `iretq` trong enter_user");
    assert!(
        swaps[0] < iret,
        "`swapgs` phải đứng TRƯỚC `iretq` (sau `iretq` là CPL3, không còn đặc quyền)"
    );
    assert!(
        body.iter()
            .any(|l| l.contains("needs_swap_before_user") || l.contains("user_gs_ok")),
        "`swapgs` của `enter_user` phải **có điều kiện** (`int 0x80` không lật GS ⇒ swap lần hai là lật sai chiều)"
    );
    // Bằng chứng đo được: `GS.base` phải được **đọc lại** (không tin trạng thái suy đoán).
    assert!(
        body.iter().any(|l| l.contains("MSR_IA32_GS_BASE")),
        "`enter_user` phải đọc `IA32_GS_BASE` để biết cặp GS đang lệch hay không"
    );
}

/// Stub `syscall` phải giữ **đúng một** `swapgs` vào + **đúng một** ra (bất biến 1 của
/// `syscall_fast.rs` — trước đây **0 test** nào kiểm, audit G10).
#[test]
fn fast_stub_has_exactly_one_swapgs_pair() {
    let src = include_str!("../src/asm/syscall.rs");
    let start = src
        .find("vifast_isr_syscall_fast:")
        .expect("không thấy nhãn `vifast_isr_syscall_fast`");
    let body = code_lines(&src[start..]);
    let swaps: Vec<usize> = body
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains("\"swapgs\""))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        swaps.len(),
        2,
        "stub `syscall` phải có đúng 2 `swapgs` (một vào, một ra); thấy {}",
        swaps.len()
    );
    let sysret = body
        .iter()
        .position(|l| l.contains("\"sysretq\""))
        .expect("không thấy `sysretq`");
    assert!(
        swaps[0] < swaps[1] && swaps[1] < sysret,
        "thứ tự phải là: swapgs vào … swapgs ra … sysretq"
    );
}

/// **Mô hình** state machine của cặp MSR (`swapgs` đảo `GS.base` ↔ `KERNEL_GS_BASE`) qua **ba**
/// cửa rời/vào kernel: `Return` của `syscall`, `Exit` của `syscall`, và `int 0x80`.
///
/// # Tên nói đúng phạm vi (MINOR-10 của review `KT-417c`)
///
/// Đây **chỉ là mô hình**: nó tự định nghĩa `GsPair`/`swapgs` và **không** gọi `enter_user` (trên
/// host hàm đó là stub panic). Test ràng buộc **mã** là
/// [`enter_user_must_restore_gs_before_iretq`] (đọc asm) + `fast_stub_has_exactly_one_swapgs_pair`;
/// tên cũ `gs_pair_survives_every_way_out` overclaim ("mọi đường") nên đã đổi thành tên nêu đúng
/// ba cửa được mô hình hoá.
///
/// Ca âm ở cuối mô phỏng X2: bỏ bước chuẩn hoá của `enter_user` ⇒ lần `syscall` kế có
/// `GS.base = 0` và `mov gs:[8], rsp` ghi vào **VA 8** (ngoài vùng scratch).
#[test]
fn gs_pair_model_for_syscall_return_exit_and_int80() {
    /// Hai MSR mà `swapgs` đảo (SDM Vol 2A "SWAPGS").
    struct GsPair {
        gs_base: u64,
        kernel_gs_base: u64,
    }
    fn swapgs(m: &mut GsPair) {
        core::mem::swap(&mut m.gs_base, &mut m.kernel_gs_base);
    }

    // `syscall_fast::init`: ring 3 chạy với `GS.base = 0`, scratch của kernel ở `KERNEL_GS_BASE`.
    let mut m = GsPair {
        gs_base: USER_GS_BASE,
        kernel_gs_base: FAKE_KERNEL_GS,
    };
    assert!(user_gs_ok(m.gs_base));

    // (1) `syscall` vào: một `swapgs` ⇒ kernel dùng `gs:[0]`/`gs:[8]` **trong vùng scratch**.
    swapgs(&mut m);
    assert_eq!(m.gs_base, FAKE_KERNEL_GS);
    let user_rsp_slot = m.gs_base + 8;
    assert!(
        (FAKE_KERNEL_GS..FAKE_KERNEL_GS + 32).contains(&user_rsp_slot),
        "`gs:[8]` của kernel phải trỏ trong scratch, không phải VA 8"
    );

    // (2) Đường `Return`: đuôi stub `swapgs` một lần ⇒ về đúng base ring 3 trước `sysretq`.
    swapgs(&mut m);
    assert!(user_gs_ok(m.gs_base));

    // (3) Đường `Exit`: đi vào bằng `syscall` rồi **không** quay lại đuôi stub ⇒ GS còn scratch.
    swapgs(&mut m);
    assert_eq!(m.gs_base, FAKE_KERNEL_GS, "Exit để lại GS.base của kernel");

    // `enter_user` (nơi duy nhất mọi `iretq` về CPL3 đi qua) phải chuẩn hoá **có điều kiện**.
    assert!(
        needs_swap_before_user(m.gs_base),
        "GS.base còn là scratch ⇒ enter_user phải swapgs bù"
    );
    swapgs(&mut m);
    assert_eq!(m.gs_base, USER_GS_BASE);
    assert!(user_gs_ok(m.gs_base));

    // (4) `syscall` kế tiếp: một `swapgs` ⇒ GS lại là scratch, `mov gs:[8], rsp` ghi **trong**
    // vùng scratch. Đây là điều X2 bảo đảm: lần vào thứ hai **không** ghi vào VA 8.
    swapgs(&mut m);
    assert_eq!(m.gs_base, FAKE_KERNEL_GS);
    assert!((FAKE_KERNEL_GS..FAKE_KERNEL_GS + 32).contains(&(m.gs_base + 8)));

    // (5) Cửa `int 0x80` (đường thứ ba, MINOR-10): **không** `swapgs` khi vào — kernel của cửa
    //     này không dùng `gs:[0]`/`gs:[8]`, và `iretq` trả lại **nguyên** `GS.base = 0`. Vì vậy
    //     `enter_user` **không** được swap cho cửa này (`needs_swap_before_user(0) == false`);
    //     swap ở đây mới là lỗi (kernel CPL0 mang GS của ring 3 / ring 3 nhận GS của kernel).
    let mut i80 = GsPair {
        gs_base: USER_GS_BASE,
        kernel_gs_base: FAKE_KERNEL_GS,
    };
    assert!(user_gs_ok(i80.gs_base));
    assert!(
        !needs_swap_before_user(i80.gs_base),
        "int 0x80 từ CPL3 để GS.base = 0 ⇒ enter_user KHÔNG được swapgs"
    );
    // iretq của cửa này không lật GS ⇒ trạng thái về ring 3 vẫn đúng cặp.
    assert_eq!(i80.gs_base, USER_GS_BASE);
    assert!(user_gs_ok(i80.gs_base));
    // Ca âm: nếu ai đó `swapgs` **vô điều kiện** trên đường `int 0x80` (đúng MINOR-9), thì lúc về
    // ring 3 `GS.base` là scratch của kernel ⇒ `syscall` kế `swapgs` đảo lại thành 0 ⇒ ghi VA 8.
    swapgs(&mut i80); // đột biến: swap vô điều kiện
    assert_eq!(
        i80.gs_base, FAKE_KERNEL_GS,
        "đột biến: swap vô điều kiện để GS.base = scratch của kernel khi ở CPL3"
    );
    swapgs(&mut i80); // `syscall` kế trên ring 3
    assert_eq!(i80.gs_base, USER_GS_BASE, "đột biến: GS.base = 0 (như X2)");
    assert_eq!(
        i80.gs_base + 8,
        8,
        "đột biến: `mov gs:[8], rsp` ghi VA 8 ⇒ #PF CPL0 trên stack user"
    );

    // ---- Đối chứng âm: **bỏ** bước chuẩn hoá của `enter_user` (đúng bug X2).
    let mut bug = GsPair {
        gs_base: FAKE_KERNEL_GS, // Exit không khép cặp
        kernel_gs_base: USER_GS_BASE,
    };
    swapgs(&mut bug); // `syscall` kế: swapgs đảo ⇒ GS.base = 0
    assert_eq!(bug.gs_base, USER_GS_BASE, "thiếu swapgs bù ⇒ GS.base = 0");
    assert_eq!(
        bug.gs_base + 8,
        8,
        "thiếu swapgs bù ⇒ `mov gs:[8], rsp` ghi VA 8 (kernel text RO) ⇒ #PF CPL0 trên stack user"
    );
    assert!(
        !(FAKE_KERNEL_GS..FAKE_KERNEL_GS + 32).contains(&(bug.gs_base + 8)),
        "đối chứng âm: VA 8 phải ngoài vùng scratch"
    );
}

// =============================================================================================
// X3 — cửa nhanh không có CS: "đã vào từ CPL3" phải suy từ RIP đo được
// =============================================================================================

/// **Đỏ-trước**: `cs` của cửa nhanh là hằng `sysret_cs()` ⇒ `is_user_cs(cs)` **luôn** đúng ⇒
/// `user=1` không đo gì. Sau vá: `cs` là sentinel [`SYSCALL_FAST_NO_CS`]; `user` suy từ `rip`.
///
/// # **MINOR-6** — tên/ý niệm của đại lượng thay thế
///
/// Đại lượng là **`rip_in_loaded_user_code`** ("RIP nằm trong một **vùng mã user đã nạp**"), không
/// phải "đã vào từ CPL3". Hai điểm phải nói rõ để không đọc quá lời:
///
/// 1. **Độc lập SMEP**: `SMEP` chỉ chặn *kernel thực thi* trang user. Bật hay tắt `SMEP`, phép
///    phân loại "RIP trong vùng mã user" **không đổi** — test này vì vậy không giả định `SMEP=1`
///    (bản `KT-417c` trước hotfix ngầm giả định vậy). Hệ quả chiều ngược: trên `-cpu qemu64`
///    (`SMEP=0`) kernel gọi `syscall` **từ** trang user vẫn cho `true`; đó là **giới hạn có tên**
///    của đại lượng thay thế, không phải bằng chứng bảo mật duy nhất (bằng chứng thật là cặp
///    `swapgs`/`enter_user` + `CS` của cửa `int 0x80`).
/// 2. **Ba vùng mã user** (MINOR-6 điểm 2): cửa sổ tĩnh, cửa sổ `VSpace` động, **và** cửa sổ
///    chương trình nạp từ ELF `ELF_USER_WINDOW_BASE..ELF_USER_WINDOW_END` (shell `0x7000_0000`, procsrv
///    `0x7020_0000`). Thiếu vùng thứ ba thì hai chương trình CPL3 hợp lệ bị `user=0`.
#[test]
fn fast_gate_has_no_cs_so_user_must_come_from_rip() {
    // Sentinel **không** phải selector user (0 = null descriptor) — nếu ai truyền `USER_CS` vào
    // cửa nhanh thì đó là **tự khai**, không phải bằng chứng.
    assert_eq!(SYSCALL_FAST_NO_CS, 0);
    assert!(!is_user_cs(SYSCALL_FAST_NO_CS));

    let static_rip = USER_CODE_VA + 0x25;
    let vspace_rip = VSPACE_CODE_VA + 0x40;
    // Vùng 3: hai chương trình ELF của ảnh sản phẩm (VA đo được trên QEMU: shell 0x700000d0,
    // procsrv 0x70200010 — audit MINOR-6 điểm 2).
    let shell_rip = ELF_USER_WINDOW_BASE + 0xd0;
    let procsrv_rip = ELF_USER_WINDOW_BASE + 0x20_0010;
    assert!(
        rip_in_loaded_user_code(static_rip),
        "RIP trong cửa sổ mã tĩnh"
    );
    assert!(
        rip_in_loaded_user_code(vspace_rip),
        "RIP trong cửa sổ VSpace"
    );
    assert!(
        rip_in_loaded_user_code(shell_rip),
        "RIP của shell (0x700000d0) trong cửa sổ ELF"
    );
    assert!(
        rip_in_loaded_user_code(procsrv_rip),
        "RIP của procsrv (0x70200010) trong cửa sổ ELF"
    );
    // Biên trang (MINOR-6 điểm 3): `RCX` là địa chỉ **sau** `syscall` ⇒ `code_end` hợp lệ.
    assert!(
        rip_in_loaded_user_code(VSPACE_CODE_VA + USER_CODE_BYTES),
        "RIP = code_end (lệnh syscall ở byte cuối trang) phải hợp lệ"
    );
    assert!(!rip_in_loaded_user_code(
        VSPACE_CODE_VA + USER_CODE_BYTES + 1
    ));
    assert!(!rip_in_loaded_user_code(USER_CODE_VA - 8));
    assert!(!rip_in_loaded_user_code(ELF_USER_WINDOW_END));
    // Canonical: nửa cao (kernel) **không** phải user, dù rơi đúng số học của cửa sổ.
    assert!(!rip_in_loaded_user_code(0xffff_ffff_8000_0000));
    assert!(!rip_in_loaded_user_code(0x10_0000)); // identity map của ảnh kernel
                                                  // SMEP-independence: hàm **không** có tham số SMEP. Hai "chế độ" dưới đây chỉ là tài liệu
                                                  // hoá: kết quả phân loại không phụ thuộc SMEP (khác giả định của bản trước hotfix).
    for smep in [0u8, 1u8] {
        assert_eq!(
            u8::from(rip_in_loaded_user_code(shell_rip)),
            1,
            "SMEP={smep}: phân loại RIP không được phụ thuộc SMEP"
        );
    }

    // Cửa nhanh: không CS + RIP **đo được** trong cửa sổ user ⇒ user.
    assert!(user_from_entry(true, SYSCALL_FAST_NO_CS, vspace_rip));
    assert!(user_from_entry(true, SYSCALL_FAST_NO_CS, static_rip));
    // Đúng bug X3: truyền `sysret_cs()` (selector user) làm "bằng chứng" ⇒ **không** được coi là user.
    assert!(
        !user_from_entry(true, USER_CS as u64, vspace_rip),
        "cs tự khai của cửa nhanh không phải bằng chứng đã vào từ CPL3"
    );
    // RIP ngoài cửa sổ user (kernel lỡ `syscall` ở CPL0) ⇒ không phải user.
    assert!(!user_from_entry(true, SYSCALL_FAST_NO_CS, 0x10_0000));

    // Cửa `int 0x80`: `cs` do **CPU** đẩy ⇒ đo thật; RIP không tham gia.
    assert!(user_from_entry(false, USER_CS as u64, 0));
    assert!(!user_from_entry(false, KERNEL_CS as u64, vspace_rip));
    assert!(!user_from_entry(false, SYSCALL_FAST_NO_CS, vspace_rip));
}

// =============================================================================================
// X2 vòng 2 — cặp MSR phải đúng **cả hai** phía; và mã kbin phải thật sự dùng hàm của crate
// =============================================================================================

/// `enter_user` chỉ kiểm `GS.base == 0` là **thiếu**: `KERNEL_GS_BASE` sai (scratch hart khác)
/// vẫn qua chốt và lần `syscall` sau lấy `gs:[0]`/`gs:[8]` của hart khác. Test **nhân thuần**
/// `user_gs_pair_ok_with` để kiểm cả hai chiều mà không cần `init` (host không có MSR).
#[test]
fn gs_pair_must_match_user_base_and_this_hart_scratch() {
    let scratch = FAKE_KERNEL_GS;
    assert!(
        user_gs_pair_ok_with(0, scratch, scratch),
        "cặp đúng: GS=0, KGS=scratch hart"
    );
    // Ảnh **chưa** khởi tạo cửa `syscall` (product-shell) có `KERNEL_GS_BASE = 0`: trạng thái boot
    // hợp lệ, không được `halt(5)` oan lúc shell xuống CPL3 (tái hiện 2026-11-28).
    assert!(
        user_gs_pair_ok_with(0, 0, scratch),
        "KGS=0 là trạng thái boot của ảnh không dùng syscall"
    );
    // Sai `GS.base`: ring 3 chạy với GS của kernel (đúng lớp X2).
    assert!(!user_gs_pair_ok_with(scratch, scratch, scratch));
    // Sai `KERNEL_GS_BASE`: scratch của hart **khác** ⇒ `syscall` sau lấy stack của hart khác.
    assert!(!user_gs_pair_ok_with(0, scratch + 0x1000, scratch));
    // `gs_is_kernel` là **hàm duy nhất** kiểm được phía kernel. Host test khác
    // (`tests/syscall_fast.rs`) có thể đã `set_kernel_stack` nên **không** giả định scratch = 0:
    // đọc chính giá trị đó rồi kiểm quan hệ, và một giá trị chắc chắn khác.
    assert!(gs_is_kernel(0, gs_scratch(0)));
    assert!(!gs_is_kernel(0, 0xdead_beef_0000));
}

/// **Chốt chống revert** ở tầng mã `kbin` (crate không host-testable): handler **phải** gọi
/// `resume_rip_offset(via_syscall)` (X1) và kiểm `gs_is_kernel` tại cửa vào (X2 vòng 2). Nếu ai
/// quay lại ghi `frame + SYSCALL_FRAME_RIP` cho cả hai cửa, hoặc bỏ phép kiểm GS, test này ĐỎ.
/// **KT-424 #0** — `Switched` phải được sinh từ cửa `syscall` (audit MAJOR-2) và là syscall
/// **sau** `Exit` (MAJOR-1b). Chương trình ring 3 pha core gọi `Tcb.Suspend(Defer)` bằng
/// `syscall`; nếu ai đổi lại `int 0x80` thì nhánh `resume_rip_offset(via_syscall)` lại thành code
/// chết và test này ĐỎ (bằng chứng chạy ở `run-x86_64.sh` ca âm (mm) cũng sẽ bắt).
#[test]
fn core_phase_must_switch_via_syscall() {
    let core = include_str!("../../vifast-kbin-x86_64/src/coretest.rs");
    assert!(
        core.contains("\"mov r10, {defer}\",\n    \"syscall\","),
        "pha core phải gọi Tcb.Suspend(Defer) qua `syscall` (KT-424 #0 / audit MAJOR-2)"
    );
    assert!(
        !core.contains("\"mov r10, {defer}\",\n    \"int 0x80\","),
        "Suspend(Defer) không được quay lại `int 0x80` — nhánh resume cửa nhanh sẽ thành code chết"
    );
}

#[test]
fn kbin_must_use_the_shared_resume_and_gs_checks() {
    let kbin = include_str!("../../vifast-kbin-x86_64/src/umode.rs");
    assert!(
        kbin.contains("resume_rip_offset(via_syscall)"),
        "kbin phải dùng resume_rip_offset(via_syscall) — không tự chọn ô RIP/RCX"
    );
    assert!(
        kbin.contains("gs_is_kernel(hart_in, gs_base_in)"),
        "kbin phải kiểm GS.base tại cửa vào `syscall` bằng gs_is_kernel"
    );
    assert!(
        !kbin.contains("frame + SYSCALL_FRAME_RIP as u64,\n                entry"),
        "không được quay lại ghi ô RIP 136 cho cửa nhanh (X1)"
    );
    let trap = include_str!("../src/asm/trap.rs");
    assert!(
        trap.contains("user_gs_pair_ok(gs_base, kernel_gs_base, hart)"),
        "enter_user phải đòi **cả cặp** MSR, không chỉ GS.base"
    );
}
