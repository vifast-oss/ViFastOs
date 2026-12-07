// SPDX-License-Identifier: MIT OR Apache-2.0
//! **U-mode (ring 3) trên x86_64** — dữ liệu + helper thuần cho K5' bước 4 (KT-270, D2-207).
//!
//! # Vì sao tệp này **không** có `unsafe` và **không** asm
//!
//! Crate giữ `#![deny(unsafe_code)]`; `unsafe` chỉ ở [`crate::asm`] (D2-17). Tệp này là **dữ
//! liệu** mà cả asm lẫn handler dùng:
//!
//! - **VA** của trang mã ring 3 và trang stack user ([`USER_CODE_VA`], [`USER_STACK_VA`]) — hai
//!   VA **canonical nửa thấp** nằm ngoài identity map 1 GiB và ngoài MMIO map 3..4 GiB của ảnh;
//! - **selector** user code/data ([`USER_CS`], [`USER_SS`]) — lấy từ [`crate::gdt`] (KT-261), không
//!   chép tay `0x23`/`0x1B`;
//! - **`RFLAGS`** cho `iretq` xuống ring 3 ([`USER_RFLAGS`]) — `IF = 1` (bit 9) + bit 1 luôn 1;
//! - **bố cục frame** của stub `int 0x80` ([`SYSCALL_FRAME_*`]) — khớp **tuyệt đối** với thứ tự
//!   `push` của stub trong [`crate::asm`] (test host chốt);
//! - **`SyscallRet`** — kiểu trả của handler `syscall_dispatch` (hai `u64` theo SysV AMD64:
//!   `rax` = error, `rdx` = value).
//!
//! Nhờ vậy toàn bộ hình học U-mode chạy được trên host (`tests/umode.rs`), kể cả **đột biến
//! `cs` để ring 0** (đột biến (i) của KT-270): nó làm [`is_user_cs`] sai ngay ở tầng dữ liệu.
//!
//! # Hợp đồng với `spec/abi.toml`
//!
//! Quy ước gọi (`rax` = số hiệu + error, `rdx` = MessageInfo + value, `rdi`/`rsi` = tham số,
//! `r10`/`r8`/`r9`/`r12` = 4 MR, chuyển bằng `int 0x80`) là **nguồn sự thật** ở `spec/abi.toml`
//! `[calling.x86_64]` (D2-207) và được `vifast-gen` sinh thành hằng trong
//! `vifast_abi::generated` (`X86_64_*`). Ảnh dùng hằng **sinh** cho **số hiệu syscall**
//! (`SYS_DEBUG_PUT_STR`, `SYS_EXIT`); tên thanh ghi trong asm của ảnh là chỗ duy nhất còn viết
//! tay — hành vi được đo bằng TAP 12/13/14 trên QEMU (sai thanh ghi ⇒ số hiệu đọc ra 0 ⇒ TAP
//! `not ok`), không thể chứng minh bằng test host.

use crate::exc;
use crate::gdt;

/// VA **canonical nửa thấp** của trang mã ring 3 (map `US = 1`, chỉ đọc + exec).
///
/// Chọn `0x0000_0040_0000_0000` (256 GiB): ngoài identity map 1 GiB của ảnh, ngoài MMIO map
/// `0xC000_0000..0x1_0000_0000`, và **canonical nửa thấp** (bit 47 = 0, bit 63..48 = 0) nên đi
/// qua `PML4[0]` — cùng gốc với identity map nhưng `PDPT[256]` là một cây riêng (PML4[0] đã
/// `US = 1`; identity map vẫn supervisor vì `PDPT[0]` giữ `US = 0`).
pub const USER_CODE_VA: u64 = 0x0000_0040_0000_0000;

/// Cỡ trang mã ring 3 — **một** trang 4 KiB (linker `ASSERT` section `.user` vừa một trang).
///
/// **KT-304** dùng hằng này để [`crate::sched::switch_frame_ok`] kiểm `rip` của frame ring 3 nằm
/// trong trang mã user: chạy mã kernel ở CPL3 là fault ngay lệnh đầu.
pub const USER_CODE_BYTES: u64 = 0x1000;

/// VA **canonical nửa thấp** của trang stack ring 3 (map `US = 1`, đọc + ghi, `NX = 1`).
pub const USER_STACK_VA: u64 = 0x0000_0040_0000_1000;

/// Cỡ trang stack user — **một** trang 4 KiB (đủ cho stub ring 3 của bước này, không phải stack
/// đầy đủ).
pub const USER_STACK_BYTES: u64 = 0x1000;

/// Đỉnh stack user = `RSP` lúc `iretq` (stack mọc xuống).
pub const USER_STACK_TOP: u64 = USER_STACK_VA + USER_STACK_BYTES;

// ---------------------------------------------------------------------------------------------
// **KT-340b** — cửa sổ VA của tác vụ ring 3 chạy trong `VSpace` **động**
// ---------------------------------------------------------------------------------------------
//
// `USER_CODE_VA`/`USER_STACK_VA` ở trên là cây user **tĩnh** của ảnh (`PDPT[256]`, VA 256 GiB)
// — đường của KT-270 và scheduler KT-304, **không đổi**. `VSpace` động dựng cây riêng bằng
// `vifast_pte::PageTable`, và walker áp **chính sách VA canonical 39-bit** của format x86_64
// (`X86_64_VA_BITS = 39` — D2-147): VA 256 GiB có bit 38 = 1 nhưng bit 39..63 = 0 nên **không**
// canonical theo chính sách đó (phần cứng 48-bit vẫn nhận, nhưng `PageTable::map` từ chối —
// đúng, vì kernel chọn cửa sổ 39-bit). Vì vậy tác vụ của `VSpace` dùng **base 64 GiB**
// (`0x0000_0010_0000_0000`, bit 38 = 0, `PDPT[64]`) — trong cửa sổ 39-bit, ngoài identity map
// `0..1 GiB` và ngoài MMIO `2..4 GiB`, nên không đè mapping nào của ảnh.
//
// Bố cục **cố định** của một tác vụ (mỗi trang 4 KiB):
//
// ```text
//   base + 0x0000   mã        USER_RX  (P|US, không W, không NX)
//   base + 0x1000   stack     USER_RW  (P|RW|US|NX)   — RSP bắt đầu ở base + 0x2000
//   base + 0x2000   guard     KHÔNG map (đỉnh stack chạm là fault, không tràn sang trang khác)
//   base + 0x3000   peer      của **tác vụ khác**: VSpace này KHÔNG map ⇒ ghi vào là #PF
//   base + 0x4000   probe     trang đo `INVLPG` (map → đọc → unmap → map → đọc)
// ```

/// Base VA của tác vụ ring 3 trong `VSpace` **động** — 64 GiB, canonical 39-bit (xem khối trên).
pub const VSPACE_BASE: u64 = 0x0000_0010_0000_0000;
/// VA trang **mã** (RX) của tác vụ trong `VSpace` động.
pub const VSPACE_CODE_VA: u64 = VSPACE_BASE;
/// VA trang **stack** (RW, NX) của tác vụ trong `VSpace` động.
pub const VSPACE_STACK_VA: u64 = VSPACE_BASE + 0x1000;
/// Đỉnh stack user (`RSP` lúc `iretq`) — trang `base+0x2000` là **guard** (không map).
pub const VSPACE_STACK_TOP: u64 = VSPACE_BASE + 0x2000;
/// VA "vùng của **tác vụ khác**": chỉ `VSpace` của tác vụ kia map trang này. Tác vụ đang chạy
/// ghi vào đây ⇒ `#PF` (`P = 0`, `W = 1`, `U = 1` ⇒ `err = 0x6`) — bằng chứng cô lập bộ nhớ.
pub const VSPACE_PEER_VA: u64 = VSPACE_BASE + 0x3000;
/// VA trang đo `INVLPG`: map frame A → đọc; unmap; map frame B → đọc. Thiếu `INVLPG` ⇒ đọc ra
/// dữ liệu **cũ** của frame A (đột biến `no-invlpg`).
pub const VSPACE_PROBE_VA: u64 = VSPACE_BASE + 0x4000;

/// Selector **user code** dùng thật (`0x23` = entry 4 `0x20 | RPL 3` — sau KT-417c GDT xếp
/// user **data** trước user code) — lấy từ GDT của KT-261, không chép tay.
pub const USER_CS: u16 = gdt::SELECTOR_USER_CODE_RPL3;

/// Selector **user data** dùng thật (`0x1B` = entry 3 `0x18 | RPL 3`) — lấy từ GDT của KT-261,
/// không chép tay.
pub const USER_SS: u16 = gdt::SELECTOR_USER_DATA_RPL3;

/// Selector **kernel code** (`0x08`) — `CS` của kernel, dùng để nhận ra "không hạ đặc quyền".
pub const KERNEL_CS: u16 = gdt::SELECTOR_KERNEL_CODE;

/// Selector **kernel data** (`0x10`) — `SS` của kernel.
pub const KERNEL_DS: u16 = gdt::SELECTOR_KERNEL_DATA;

/// `RFLAGS` lúc `iretq` xuống ring 3: `IF = 1` (bit 9) + bit 1 (luôn 1) = `0x202`.
///
/// `IOPL = 0`, `NT = 0`, `TF = 0` — ring 3 **không** được `in`/`out` (TSS `I/O map base = 104`
/// cũng chặn), không single-step, không task switch.
pub const USER_RFLAGS: u64 = 0x202;

/// Bit `IF` của `RFLAGS` (ngắt che được).
pub const RFLAGS_IF: u64 = 1 << 9;

/// `true` ⇔ `cs` là selector **user code** (`USER_CS` — sau KT-417c là `0x23`) — điều kiện
/// "đang thật sự ở ring 3" **khi `cs` đo được từ frame** (cửa `int 0x80`, CPU đẩy).
pub const fn is_user_cs(cs: u64) -> bool {
    cs == USER_CS as u64
}

/// `true` ⇔ `cs` là selector **kernel code** (`0x08`).
pub const fn is_kernel_cs(cs: u64) -> bool {
    cs == KERNEL_CS as u64
}

// ---------------------------------------------------------------------------------------------
// **Hotfix audit W8b (X3)** — "đã vào từ CPL3" của cửa `syscall` phải là **đại lượng đo**
// ---------------------------------------------------------------------------------------------
//
// `syscall` **không** cho biết `CS` của người gọi: CPU đặt `CS = STAR[47:32]` (kernel code)
// ngay khi vào, và stub dựng frame **không** có ô `CS` (136 B — xem
// [`SYSCALL_FAST_FRAME_BYTES`]). Bản KT-417c vì vậy truyền **hằng** `sysret_cs()` làm tham số
// `cs` cho handler ⇒ `is_user_cs(cs)` **luôn** đúng ⇒ `user=1`/TAP 12/TAP 14 mất nghĩa "đã vào
// từ ring 3" ở cửa này (audit X3).
//
// Đại lượng **đo được** thay thế là `RCX`: `syscall` ghi RIP trả về vào `RCX`, stub giữ nó trong
// ô `rcx` của frame và chuyển vào handler ở tham số `rip`. Nếu `rip` nằm trong cửa sổ **mã user**
// của ảnh thì lần vào này **đã** từ CPL3 (kernel không bao giờ chạy mã user); nếu nó nằm trong
// ảnh kernel (identity map/MMIO) thì đây là `syscall` từ CPL0 — lỗi nội bộ phải **halt có tên**.

/// Cửa sổ VA của chương trình **nạp từ ELF** (`shell` `0x7000_0000`, `procsrv` `0x7020_0000`) —
/// nửa thấp 39-bit, dưới [`VSPACE_BASE`] và trên MMIO của ảnh.
///
/// Ở đây (mô-đun **không** theo feature) vì [`rip_in_loaded_user_code`] phải dùng được trên host
/// test, còn `crate::userload` chỉ có khi bật feature `core`; `userload` **kế thừa** hai hằng này
/// (const-assert) nên không có hai nguồn.
pub const ELF_USER_WINDOW_BASE: u64 = 0x7000_0000;
/// Đỉnh cửa sổ ELF — dưới mọi cửa sổ MMIO của ảnh.
pub const ELF_USER_WINDOW_END: u64 = 0x7800_0000;

/// Giá trị **sentinel** cho tham số `cs` của cửa `syscall`: cửa này **không có** `CS` để đo.
///
/// `0` không phải selector hợp lệ (null descriptor) nên không thể nhầm với `USER_CS`/`KERNEL_CS`;
/// stub asm đẩy hằng này (không đẩy `sysret_cs()` — đó chính là tautology của audit X3).
pub const SYSCALL_FAST_NO_CS: u64 = 0;

/// `true` ⇔ `rip` là VA **canonical nửa thấp** nằm trong một **vùng mã user đã nạp** của ảnh.
///
/// # Tên và ý niệm (MINOR-6 của review `KT-417c`)
///
/// Đây là **`rip_in_loaded_user_code`**: câu hỏi nó trả lời là *"RIP này nằm trong vùng mã user
/// đã nạp không?"*, **không** phải *"lần vào này đã từ CPL3 không?"* (tên `user_rip_ok` cũ gợi ý
/// vế thứ hai — mạnh hơn thứ hàm này chứng minh được). Ba vùng:
///
/// 1. cửa sổ tĩnh [`USER_CODE_VA`] — đường KT-270/scheduler;
/// 2. cửa sổ `VSpace` động [`VSPACE_CODE_VA`] — pha umode/core/product;
/// 3. cửa sổ chương trình nạp từ ELF [`ELF_USER_WINDOW_BASE`]`..`[`ELF_USER_WINDOW_END`]
///    (`crate::userload::USER_WINDOW_*` kế thừa hai hằng này) — `shell` (`0x7000_0000`) và
///    `procsrv` (`0x7020_0000`). Thiếu vùng 3 thì hai chương trình CPL3 **hợp lệ** này bị phân
///    loại `user=0` khi chúng dùng `syscall` (MINOR-6 điểm 2).
///
/// # Phụ thuộc SMEP — nói rõ để không ai đọc quá lời
///
/// Phép kiểm **độc lập SMEP**: `SMEP` chỉ chặn *kernel thực thi* trang user; bật hay tắt nó,
/// "RIP nằm trong vùng mã user" vẫn **cùng một nghĩa**. Nhưng chiều ngược lại **không** đúng trên
/// cấu hình đo: `-cpu qemu64` có `SMEP = 0`, nên kernel gọi `syscall` **từ** một trang user vẫn
/// cho `true` — khi đó nó là "RIP trong vùng mã user", **không** phải bằng chứng "đã ở ring 3".
/// Vì vậy đại lượng này chỉ dùng làm **cửa sổ hợp lệ** (fail-closed khi RIP ra ngoài), không dùng
/// làm chứng cứ bảo mật duy nhất.
///
/// # Biên trang
///
/// `RCX` của `syscall` là địa chỉ **sau** lệnh ⇒ chấp nhận `rip == code_end` (lệnh `syscall` kết
/// thúc đúng byte cuối trang). Trước MINOR-6 dùng `<` nên biên này bị từ chối oan.
pub const fn rip_in_loaded_user_code(rip: u64) -> bool {
    // Canonical nửa thấp: bit 63..48 phải bằng dấu của bit 47 (và ở đây đòi dấu = 0).
    if (rip >> 47) & 1 != 0 || rip >> 48 != 0 {
        return false;
    }
    let in_static = rip >= USER_CODE_VA && rip <= USER_CODE_VA + USER_CODE_BYTES;
    let in_vspace = rip >= VSPACE_CODE_VA && rip <= VSPACE_CODE_VA + USER_CODE_BYTES;
    let in_elf_window = rip >= ELF_USER_WINDOW_BASE && rip < ELF_USER_WINDOW_END;
    in_static || in_vspace || in_elf_window
}

/// `true` ⇔ lần vào handler này **đã** từ ring 3, đo bằng **đại lượng thật của từng cửa**:
///
/// * cửa `int 0x80` (`via_syscall == false`): `cs` do **CPU** đẩy vào frame ⇒ `is_user_cs(cs)`;
/// * cửa `syscall` (`via_syscall == true`): **không** có `cs` (phải là [`SYSCALL_FAST_NO_CS`]) ⇒
///   suy từ `rip` ([`rip_in_loaded_user_code`]).
///
/// Cửa nhanh mà lại truyền một selector user (hằng `sysret_cs()`) ⇒ `false`: đó là tự khai, không
/// phải bằng chứng (audit X3).
pub const fn user_from_entry(via_syscall: bool, cs: u64, rip: u64) -> bool {
    if via_syscall {
        cs == SYSCALL_FAST_NO_CS && rip_in_loaded_user_code(rip)
    } else {
        is_user_cs(cs)
    }
}

/// `true` ⇔ `rflags` có `IF = 1`.
pub const fn rflags_if(rflags: u64) -> bool {
    rflags & RFLAGS_IF != 0
}

// ---------------------------------------------------------------------------------------------
// Bố cục frame của stub `int 0x80` — asm của crate dùng làm `const` operand
// ---------------------------------------------------------------------------------------------
//
// `int 0x80` từ CPL3 đẩy `SS`, `RSP`, `RFLAGS`, `CS`, `RIP` (5 qword) rồi stub đẩy `err = 0`,
// `vector = 0x80`, và **15 GPR** — cùng bố cục với frame exception chung (`crate::exc::FRAME_*`),
// nên handler đọc `nr`/tham số theo các offset dưới đây.
//
// **Thứ tự `push` quyết định offset**: stub đẩy `rax rcx rdx rbx rbp rsi rdi r8 r9 r10 r11 r12
// r13 r14 r15` — `r15` đẩy **cuối** nên nằm ở offset **0**, `rax` đẩy **đầu** nên nằm ở offset
// **112**. Đây là bẫy đã đo được ở lần chạy đầu KT-270: đọc `nr` ở offset 0 ra `r15` (địa chỉ
// entry) thay vì `rax` (số hiệu 12) — TAP 12 vẫn xanh nhưng `nr` sai; test host chốt từng offset.

/// Ô `r15` trong frame (đẩy **cuối** ⇒ offset 0).
pub const SYSCALL_FRAME_R15: usize = 0;
/// Ô `r14` trong frame.
pub const SYSCALL_FRAME_R14: usize = 8;
/// Ô `r13` trong frame.
pub const SYSCALL_FRAME_R13: usize = 16;
/// Ô `r12` (MR3) trong frame.
pub const SYSCALL_FRAME_R12: usize = 24;
/// Ô `r11` trong frame.
pub const SYSCALL_FRAME_R11: usize = 32;
/// Ô `r10` (MR0) trong frame.
pub const SYSCALL_FRAME_R10: usize = 40;
/// Ô `r9` (MR2) trong frame.
pub const SYSCALL_FRAME_R9: usize = 48;
/// Ô `r8` (MR1) trong frame.
pub const SYSCALL_FRAME_R8: usize = 56;
/// Ô `rdi` (tham số 1) trong frame.
pub const SYSCALL_FRAME_RDI: usize = 64;
/// Ô `rsi` (tham số 2) trong frame.
pub const SYSCALL_FRAME_RSI: usize = 72;
/// Ô `rbp` trong frame.
pub const SYSCALL_FRAME_RBP: usize = 80;
/// Ô `rbx` trong frame.
pub const SYSCALL_FRAME_RBX: usize = 88;
/// Ô `rdx` (MessageInfo vào, value ra) trong frame.
pub const SYSCALL_FRAME_RDX: usize = 96;
/// Ô `rcx` trong frame.
pub const SYSCALL_FRAME_RCX: usize = 104;
/// Ô `rax` (số hiệu syscall vào, error ra) trong frame — đẩy **đầu** ⇒ offset 112.
pub const SYSCALL_FRAME_RAX: usize = 112;
/// Ô `vector` (stub đẩy `0x80`) trong frame.
pub const SYSCALL_FRAME_VECTOR: usize = exc::FRAME_VECTOR_OFFSET;
/// Ô mã lỗi (stub đẩy `0`) trong frame.
pub const SYSCALL_FRAME_ERROR: usize = exc::FRAME_ERROR_OFFSET;
/// Ô `rip` (CPU đẩy — **lệnh kế tiếp `int 0x80`**) trong frame. **Chỉ** có ở frame của cửa
/// `int 0x80`: `syscall` không để CPU đẩy gì, nên trên cửa nhanh ô này **không tồn tại** — nó
/// đúng bằng [`SYSCALL_FAST_FRAME_BYTES`] (tức `rsp0`, đỉnh `__syscall_stack`). Xem
/// [`resume_rip_offset`].
pub const SYSCALL_FRAME_RIP: usize = exc::FRAME_RIP_OFFSET;
/// Ô `cs` (CPU đẩy — selector **user code** khi vào từ ring 3) — **chỉ** frame `int 0x80`.
pub const SYSCALL_FRAME_CS: usize = exc::FRAME_CS_OFFSET;
/// Ô `rflags` (CPU đẩy) — **chỉ** frame `int 0x80`.
pub const SYSCALL_FRAME_RFLAGS: usize = exc::FRAME_RFLAGS_OFFSET;
/// Ô `rsp` user (CPU đẩy khi đổi CPL) — **chỉ** frame `int 0x80`.
pub const SYSCALL_FRAME_RSP: usize = exc::FRAME_RFLAGS_OFFSET + 8;
/// Ô `ss` user (CPU đẩy khi đổi CPL) — **chỉ** frame `int 0x80`.
pub const SYSCALL_FRAME_SS: usize = exc::FRAME_RFLAGS_OFFSET + 16;

// ---------------------------------------------------------------------------------------------
// **Hotfix audit W8b (X1)** — cửa `syscall` có frame **136 B**, không có 5 ô CPU đẩy
// ---------------------------------------------------------------------------------------------
//
// Stub `vifast_isr_syscall_fast` (`asm/syscall.rs`) chỉ đẩy `err`, `vector` và 15 GPR — **17
// qword = 136 B**; nó nạp `rsp = gs:[0] = rsp0` rồi đẩy, nên `frame + 136 == rsp0` **đúng** là
// một-past-end của `__syscall_stack` — và `kbin/bootasm.rs` đặt `__ist1_stacks` **ngay sau** đó
// (`.align 4096`, cùng VA liền nhau). Vì vậy mọi offset mà handler ghi trên cửa nhanh **phải**
// `< 136`; audit X1 bắt được đúng chỗ handler ghi `frame + SYSCALL_FRAME_RIP` (= 136) cho cả hai
// cửa ⇒ 8 B đầu stack `#DF` của hart 0 bị đè.

/// Số byte frame của **cửa `syscall`** (`err` + `vector` + 15 GPR = 17 qword).
///
/// Suy từ [`crate::exc`] (nguồn sự thật của bố cục frame), không viết tay `136`.
pub const SYSCALL_FAST_FRAME_BYTES: usize = exc::FRAME_ERROR_OFFSET + 8;

/// Offset ô dùng để **trả điểm vào resume** (`Tcb.Resume` → `SyscallOutcome::Switched`).
///
/// * cửa `int 0x80`: ô `RIP` do **CPU** đẩy (`frame + 136`) — có thật trong frame 176 B, và
///   `iretq` đọc lại đúng ô đó ⇒ ghi vào là resume đúng điểm vào.
/// * cửa `syscall`: **không** có ô `RIP`; `sysretq` lấy RIP từ **`RCX`** (CPU ghi RIP trả về vào
///   `RCX` lúc vào, stub giữ nó trong ô `rcx` của frame và đọc lại ngay trước `sysretq`). Vì vậy
///   resume của cửa nhanh ghi vào ô `RCX` — **ô có thật** trong 136 B.
///
/// Đây là **một** hàm cho cả hai cửa để không ai phải nhớ "ô nào có thật ở cửa nào": audit X1
/// xảy ra đúng vì handler dùng chung `SYSCALL_FRAME_RIP` cho hai bố cục khác nhau.
pub const fn resume_rip_offset(via_syscall: bool) -> usize {
    if via_syscall {
        SYSCALL_FRAME_RCX
    } else {
        SYSCALL_FRAME_RIP
    }
}

/// 15 ô GPR của frame (đúng thứ tự `push` của stub) — dùng cho const-assert bên dưới.
const GPR_OFFSETS: [usize; 15] = [
    SYSCALL_FRAME_R15,
    SYSCALL_FRAME_R14,
    SYSCALL_FRAME_R13,
    SYSCALL_FRAME_R12,
    SYSCALL_FRAME_R11,
    SYSCALL_FRAME_R10,
    SYSCALL_FRAME_R9,
    SYSCALL_FRAME_R8,
    SYSCALL_FRAME_RDI,
    SYSCALL_FRAME_RSI,
    SYSCALL_FRAME_RBP,
    SYSCALL_FRAME_RBX,
    SYSCALL_FRAME_RDX,
    SYSCALL_FRAME_RCX,
    SYSCALL_FRAME_RAX,
];

/// `true` ⇔ **mọi** ô handler ghi trên frame của cửa `syscall` nằm trong
/// [`SYSCALL_FAST_FRAME_BYTES`]. `const fn` để thành **đỏ compile-time**, không phải đỏ test.
const fn fast_frame_slots_fit() -> bool {
    let mut i = 0;
    while i < GPR_OFFSETS.len() {
        if GPR_OFFSETS[i] + core::mem::size_of::<u64>() > SYSCALL_FAST_FRAME_BYTES {
            return false;
        }
        i += 1;
    }
    SYSCALL_FRAME_VECTOR + core::mem::size_of::<u64>() <= SYSCALL_FAST_FRAME_BYTES
        && SYSCALL_FRAME_ERROR + core::mem::size_of::<u64>() <= SYSCALL_FAST_FRAME_BYTES
}

// **Đỏ compile-time** nếu ai đổi bố cục/`push` khiến frame cửa nhanh không còn đủ chỗ cho các ô
// mà handler ghi (đúng lớp lỗi X1).
const _: () = assert!(fast_frame_slots_fit());
// Ô `RIP` của frame `int 0x80` **đúng bằng** `rsp0` của cửa nhanh ⇒ tuyệt đối không dùng cho cửa
// nhanh (đây là bất biến, không phải gợi ý).
const _: () = assert!(SYSCALL_FRAME_RIP >= SYSCALL_FAST_FRAME_BYTES);
// Ô resume của cửa nhanh phải là ô **có thật**; và 5 ô CPU đẩy phải nằm **ngoài** frame 136 B.
const _: () =
    assert!(resume_rip_offset(true) + core::mem::size_of::<u64>() <= SYSCALL_FAST_FRAME_BYTES);
const _: () = assert!(resume_rip_offset(false) == SYSCALL_FRAME_RIP);
const _: () = assert!(SYSCALL_FRAME_CS >= SYSCALL_FAST_FRAME_BYTES);
const _: () = assert!(SYSCALL_FRAME_RFLAGS >= SYSCALL_FAST_FRAME_BYTES);
const _: () = assert!(SYSCALL_FRAME_RSP >= SYSCALL_FAST_FRAME_BYTES);
const _: () = assert!(SYSCALL_FRAME_SS >= SYSCALL_FAST_FRAME_BYTES);

/// Kết quả một syscall — **hai** `u64` theo SysV AMD64: `rax` = error, `rdx` = value.
///
/// `#[repr(C)]` + hai trường `u64` ⇒ SysV phân loại hai eightbyte INTEGER và trả ở `rax:rdx`
/// (psABI §3.2.3 "Returning of Values"). Stub asm ghi hai giá trị này vào ô `rax`/`rdx` của
/// frame trước `iretq`, nên ring 3 đọc đúng `[calling.x86_64].return_error`/`return_value`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyscallRet {
    /// `0` = thành công, khác `0` = mã lỗi (1..19).
    pub error: u64,
    /// Giá trị trả (với `DebugPutStr` = số byte đã in).
    pub value: u64,
}

impl SyscallRet {
    /// Kết quả thành công với `value`.
    pub const fn ok(value: u64) -> Self {
        Self { error: 0, value }
    }

    /// Kết quả lỗi với mã `error` (1..19).
    pub const fn err(error: u64) -> Self {
        Self { error, value: 0 }
    }
}
