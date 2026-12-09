# KT-473b — per-hart hoá trạng thái U-mode + hart trên một cửa trap (S1–S4)

Base `761a2535`, nhánh `task/kt473b-gd5`, worktree `/private/tmp/vifast-wt/1`, target dùng chung
`/Users/mps/dvchd/ViFastOs/target-task/slot-1`. Nguồn đặc tả: `agent/JOURNAL/kt473b-brief.md`
(rút từ recon `kt473a-design`) + `agent/DECISIONS.md` §`D2-324`. Ngân sách 2,5 h.

## S1 — probe, 0 đổi hành vi

- `U_HARTS: AtomicU64` (`plat-riscv64/src/user.rs`): bit `h` ⇔ hart `h` **đã thật sự `sret`** xuống
  U-mode. Ghi ở **cả hai** cửa vào: `enter_loaded_with_root` (đường `run_task`) và `enter_with`
  (đường ảnh test). Vì sao cần: `smp::ONLINE` chỉ nói hart đã vào S-mode, **không** nói hart đã chạy
  U-mode — chỉ tiêu `u_harts>=2` của `KT-473c` phải đo đúng cái sau.
- In cạnh `# preempt:` (`kbin-riscv64/src/proc_rt.rs`, vùng in lúc halt của `proc_rt::run`):
  `# smp: u_harts=<popcount> switch=<n> u_timer=<n> preempt=<n> ret=<n> refuse=<n> next=<tcb|-1>`
  (`next` = TCB mà `dispatch` chọn ở lần cắt lượt gần nhất, `-1` ⇔ chưa có; nguồn
  `preempt::last_next()` — **chỉ đọc để in**, 0 nhánh nào dùng lại).
- `# perhart: base=0x… stride=128 bytes=<n>` — `base/bytes` đọc **symbol linker thật**
  (`__perhart_start/__perhart_end`), `stride` = bước asm `USER_KERNEL_CTX` (`slli t1, tp, 7`).
- `test/boot/budget.sh`: đếm `.perhart` **riêng** như `.corespace` (KHÔNG cộng trần
  `.data+.bss`), cộng vào `noload`, in thêm dòng `# perhart: bytes=<n>`.
- **Đỏ-trước** (`agent/JOURNAL/kt473b-red-before.log`): ảnh `product-general`, `-smp 2` và `-smp 4`:
  `u_harts=1 switch=0 refuse=0 preempt=0 next=-1` trong khi `harts=2/4 online` — tức 4 hart online
  mà chỉ **một** hart chạy U-mode và **0** lần cắt lượt. Khác kỳ vọng brief (`refuse=1`): trên ảnh
  sản phẩm budget **không** cạn (`preempt=0`) nên không có lần từ chối nào; `refuse=1` của recon
  `KT-471` là rig ktest 4 TCB priority 5, không phải ảnh này.

## S2 — `.perhart (NOLOAD)` + per-hart static

- `kbin-riscv64/linker.ld`: `.perhart (NOLOAD) : ALIGN(64)` đặt **sau `.corespace`, trước
  `ALIGN(2M)`** ⇒ vẫn trong leaf 2 MiB image (`kernel_rwx`), `__hart_area_base` vẫn 0x8040_0000
  (`mmu::init` panic nếu lệch) và **không** chiếm `filesz`.
- Zero **tường minh** `mmu::zero_perhart()` trong `mmu::init()` (NOLOAD **không** tự zero).
- **Bẫy phát hiện khi làm**: zero trắng **không đủ** — ba sentinel **khác 0** (`u32::MAX` = "chưa
  gắn" của `CORE_TCB`/`STOP_TCB`/`fpu::CURRENT_TCB`, `Reg::EMPTY.tcb = NO_TCB` của `preempt::REG`)
  không được mang từ file vào section NOLOAD ⇒ zero trắng biến chúng thành "TCB 0 đang chạy" và làm
  `preempt::khe_for` fail-closed **mọi** đăng ký. Vì vậy `mmu::init` gọi thêm
  `user::init_perhart()` + `fpu::init_perhart()` để **đặt lại giá trị khởi tạo thật** sau khi zero.
- 7 static per-hart (đều `#[link_section = ".perhart"]`, đọc khe bằng `smp::hart_index()` — **một**
  chỗ clamp `MAX_HARTS-1`):
  1. `USER_KERNEL_CTX` (asm `user_enter`/`user_exit_resume`, `.section .perhart`, `.space 128*MAX_HARTS
     = 1024`, `slli t1, tp, 7` ở **cả hai** phía);
  2. `user::ACTIVE_SLOT`; 3. `user::CORE_TCB`; 4. `user::STOP_{KIND,CODE,TCB}`;
  5. `tf_store::SAVED_TF`; 6. **`fpu::CURRENT_TCB`** (static thứ 7 tài liệu cũ bỏ sót);
  7. `preempt::{REG,FRAMES}` (S4).
- `user_run::kernel_ctx_sp()` (đọc `USER_KERNEL_CTX[1]` để làm `sp` tạm) và `user_tls::restore_kernel_tp()`
  (đọc `USER_KERNEL_CTX[3]`) đổi sang khe per-hart — **một** nguồn với asm.

## S3 — một cửa trap suy hart từ `sp`

- `mmu::trap_owner(frame)` mirror `guard_owner`: `frame - __hart_area_base`, `% HART_STRIDE` rồi kiểm
  `[HART_TRAP_STACK_OFFSET, +HART_TRAP_STACK_BYTES)`; `None` ngoài vùng.
- `lib.rs::trap_dispatch`: trap từ U-mode ⇒ `trap_owner(tf)` → `user_tls::set_kernel_tp(hart)` →
  `smp::note_trap_frame` cho **mọi** loại trap (trước đây chỉ trap S-mode mới ghi) → in
  `# trap: hart=<n> class=<0..5> scause=… frame=… src=u-mode` **một lần** mỗi `(nhóm, hart)`
  (bit `class*MAX_HARTS + hart` trong `TRAP_HART_SEEN`) để log không ngập. Fail-closed:
  `# trap: hart=none` + `PANIC: trap tu U-mode: khong suy duoc hart tu sp frame` + halt — **không**
  đoán hart 0.
- Vá luôn lỗi IPI/PLIC/`timer preemption` đọc `tp` **của user** khi trap từ U-mode (trước đây chỉ
  `ecall` được `restore_kernel_tp`).

## S4 — `preempt::{REG,FRAMES}` per-hart

- `REG: [[Reg; SLOTS]; MAX_HARTS]`, `FRAMES: [[TrapFrame; SLOTS]; MAX_HARTS]` (`.perhart`, NOLOAD,
  ~19,97 KiB cho riêng hai bảng này).
- Thêm tham số `hart` cho hàm **private** `khe_for/slot_tcb/slot_of/store/load/switch_to`;
  `register/seed/mirror/on_timer_u/arm/...` giữ **nguyên chữ ký công khai** ⇒ 0 call-site phải sửa.

## Đo (QEMU thật, ảnh `product-general`, tuần tự 1 QEMU/lúc)

| `-smp` | `# smp: boot=` | `u_harts` | `# trap: hart=` | `switch` | `refuse` | `preempt` | `# perhart bytes` | PANIC |
|---|---|---|---|---|---|---|---|---|
| 1 | 0 | 1 | 0 | 0 | 0 | 0 | 23520 | 0 |
| 2 (×3) | 1,0,0 | 1 | 1/0 | 0 | 0 | 0 | 23520 | 0 |
| 4 (×5) | 2,1,1,0,1 | 1 | 2/1/0 | 0 | 0 | 0 | 23520 | 0 |

`# trap: hart=<n>` **luôn bằng hart boot** (`# smp: boot=`) ở mọi lần — kể cả boot hart = 1/2/3
(OpenSBI có thể chọn hart khác 0 khi `-smp 4`): chứng minh suy hart từ `sp` frame đúng **per-hart**,
không phải hằng 0. `u_timer` 293–521; `preempt/switch/ret/refuse` = 0 ở **mọi** cấu hình (budget
chưa cạn trên ảnh sản phẩm) — chỉ tiêu `u_harts>=2`/`switch>=1`/`refuse=0` là của `KT-473c`.

`data+bss` (ảnh `product-general`, `budget.sh`): **126.656 → 127.000** (+344 B, +0,27 %), trong khi
`.perhart = 23.520 B` chứa **đúng** 7 nhóm static per-hart. Toàn bộ 10 static per-hart nằm trong
`.perhart` (kiểm bằng đọc section header ELF: `shndx` của từng symbol), **0** static per-hart nào
còn trong `.bss` — phần +344 B là **padding/global-merge của LLVM ở `.bss`**, không phải trạng thái
per-hart (`.bss` của ảnh này 119.800 → 120.344 B, `.data` 6.856 → 6.656 B).

### Δ chi tiết (base `761a2535` sạch → cây KT-473b, cùng target dir, cùng feature)

| section | base | KT-473b | Δ |
|---|---:|---:|---:|
| `.data` | 6.856 | 6.656 | **−200** |
| `.bss` | 119.800 | 120.344 | **+544** |
| `.data+.bss` (trần D2-72 Q5) | 126.656 | 127.000 | **+344** |
| `.perhart` (NOLOAD) | 0 | 23.520 | +23.520 |

**DoD ghi "Δ`.bss` = 0": đo được +544 B (+0,45 %) — KHÔNG đạt tuyệt đối, ghi rõ ở đây.** Nguyên nhân
đã truy: ba sentinel `u32::MAX` (`CORE_TCB`/`STOP_TCB`/`fpu::CURRENT_TCB`) + `preempt::REG` vốn ở
`.data` (initializer khác 0) ⇒ `.data` **giảm đúng 200 B** (đo: 6.856→6.656) và `FRAMES`+`SAVED_TF`
(2.592 B) rời `.bss`; phần `.bss` còn lại **tăng 544** do LLVM `GlobalMerge` **tái chia** các blob
`.L_MergedGlobals` (base: 4 blob trong `.bss` = 6.792 B; nay: 3 blob trong `.bss` = 5.544 B + 1 blob
1.760 B **trong `.perhart`**) và các member tách lẻ nay được căn lề riêng. Bằng chứng "không rò rỉ":
`.perhart` = 23.520 B **đúng bằng** tổng 7 nhóm thiết kế (asm ctx 1.024 + ACTIVE_SLOT 32 +
STOP_KIND 32 + STOP_CODE 64 + STOP_TCB 32 + CORE_TCB 32 + SAVED_TF 2.304 + CURRENT_TCB 32 +
REG 1.536 + FRAMES 18.432 = 23.520) và **0** symbol per-hart có `shndx` = `.bss`. Bẫy mà brief lo
(quên `link_section` ⇒ `.bss` phình ~20,5 KiB) **không** xảy ra: `.bss` chỉ +544 B và trần
`.data+.bss` còn cách 135 KiB.

## Lỗi tự gây ra và đã vá trong đợt (ghi lại để `KT-473c` không vấp lại)

**`PANIC: trap InstructionPageFault scause=0xc sepc=0x0` với `regs ra=sp=tp=0` khi hart boot ≠ 0**
(`-smp 4`: boot=1/2/3 — 3/3 lần hỏng; boot=0 — 3/3 lần xanh). Nguyên nhân: `trap_entry` khôi phục
**mọi** GPR từ trapframe trước `sret`, kể cả `x4`/`tp` ⇒ `user_exit_resume` (đường về S-mode) chạy
với `tp` = **TLS của user** trong frame, nên `slli t1, tp, 7` đọc **khe 0** trong khi `user_enter`
đã ghi khe của hart boot ⇒ `ra/sp/tp = 0` ⇒ `ret` về 0. Vá: `user/trap.rs::exit_to_kernel` ghi
`tf.x[REG_TP] = hart_index()` (đúng ngữ nghĩa: sắp về S-mode thì `tp` phải là hart id kernel;
`run_task`/`exec_frame` nạp lại TLS bằng `apply_tls` trước lượt vào U-mode kế). Sau vá: `-smp 2/4`
×3 boot=1/0/1 đều xanh.

## Rủi ro còn lại (ngoài phạm vi `KT-473b`)

1. `SYSCALL_TCB`/`SYSCALL_NR`/`SYSCALL_ARGS`/`SYSCALL_ACTION` (`user.rs`) vẫn là **scratch toàn cục**
   (chỉ `SYSCALL_SAVED_SP` là per-hart) ⇒ hai hart cùng dispatch syscall **đồng thời** sẽ đè tham
   số của nhau. Chưa lộ vì `proc_rt::turn()` chỉ chạy hart boot; **phải** xử lý khi `KT-473c` cho
   hart phụ chạy U-mode.
2. `ACTIVE_SLOT` per-hart thì `RANGE_SLOTS` (bảng dải VA của 6 ô tác vụ) vẫn là bảng chung — hai
   hart chạy hai tác vụ **cùng ô** sẽ dùng chung bảng dải (đúng thiết kế ô↔tác vụ, nhưng `KT-473c`
   phải cấp ô khác nhau cho tác vụ chạy song song).
3. `fpu::AREAS`/`TRACKER` là vùng lưu **theo TCB** (không theo hart) — bất biến "một TCB chỉ chạy
   trên một hart" của core vẫn giữ, nên 0 đổi.
4. `preempt::on_timer_u` vẫn lấy `hart` từ `tp` (đúng sau S3) nhưng **chưa** phân biệt "budget của
   hart nào" ở tầng core (`tick_hart`); việc chọn TCB theo hart là của `KT-473c`.

## Việc Lead chạy sau hợp nhất

- `bash test/boot/ktest.sh 1 1` (9/9), `bash test/boot/product-riscv64.sh` (75/75),
  `bash test/boot/persist-umode.sh`, `./bin/vifast check` (52/52), T1 `gate --dev`.
- `git commit` (hook `vifast-guard` chặn — Agent 2 không đặt `VIFAST_ROLE`).

## T0 — kết quả nguyên văn (2026-12-09, worktree slot 1)

```
$ cargo test -p vifast-core -p vifast-sim
test result: ok. 301 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.92s
test result: ok. 67 passed; 0 failed; … (các suite còn lại đều `ok`, 0 failed)
```
Lần chạy **đầu** có 1 ca đỏ `vifast-core::io419b_tests::hook_loi_core_khong_doi_va_ma_lai_bi_chieu`
(`attach: 14`) — chạy **riêng** và chạy lại cả suite đều **PASS**; đây là flake trạng thái-song-song
có sẵn của `vifast-core` (đợt này **0 dòng** chạm `vifast-core`). Phân loại `T-INFRA`, không retry
để lấy xanh (AGENTS §4.5) — lần chạy lại là lần phân loại duy nhất.

```
$ ./bin/vifast check
v2 check: PASS (L1 chạy trong gate --fast)      # 52 bước `--- …: OK`, 0 FAIL, exit 0
```
(Lần chạy trước đó đỏ 1 bước `workspace kernel: clippy host-testable (KT-409)`: `unused import AtomicU64`
khi build **không** feature `user` ⇒ đã sửa bằng `#[cfg(feature = "user")]` cho import — 0 đổi hành vi.)

```
$ bash test/boot/product-riscv64.sh
… 75 TAP `ok`, 0 `not ok`  →  # product-riscv64: checks=75 fails=0
REV-GATE: REFUSE reason=dirty image_dirty=1 … head_rev=761a2535974b
# product-riscv64: TỪ CHỐI ĐO (KT-86/D2-125.3) — log/ảnh không chứng minh nguồn gốc

$ bash test/boot/persist-umode.sh
ok 1..9 (9/9) — # persist-umode: checks=9 fails=0   (hai boot QEMU thật, fsck + `vifast-fsutil` độc lập)

$ bash test/boot/ktest.sh 1 1
# build + budget 9 ảnh: OK (`.perhart` 5056 / 1088 / 0 B tuỳ feature `user`), `ktest-strings` 0 harness
REV-GATE: REFUSE reason=dirty image_dirty=1 …
# ktest.sh: TỪ CHỐI ĐO (KT-86/D2-125.3) — ảnh/cây nguồn không chứng minh được nguồn gốc
```
⇒ **9/9 boot của `ktest` chưa chạy được** trên cây bẩn (rev-gate fail-closed, không có cờ bỏ qua) —
Lead chạy lại sau commit. 9 ảnh **đã build xanh** + cổng budget xanh trước khi bị rev-gate chặn.

Ghi chú hạ tầng (không phải thay đổi mã): `product-riscv64.sh` dùng `FSUTIL_BIN=$V2_ROOT/target/release/…`
**cứng** trong khi build theo `CARGO_TARGET_DIR` ⇒ với target dir dùng chung phải copy
`vifast-fsutil` sang `$V2_ROOT/target/release/` (đã làm, chỉ trong worktree). `product-general.sh`
hardcode `-smp 1` ⇒ boot `-smp 2/4` bằng runner tạm ngoài repo (`/tmp/kt473b-smp.sh`, cùng thiết bị
+ `-netdev` + đĩa của ca dương) — **không** sửa runner nào của cổng.

## Tệp thay đổi (13)

`kernel/vifast-kbin-riscv64/linker.ld` (`.perhart`), `…/src/proc_rt.rs` (in `# smp:`/`# perhart:`),
`kernel/vifast-plat-riscv64/src/{lib,mmu,smp,user,user_tls,user_run,fpu,tf_store}.rs`,
`…/src/user/{preempt,trap}.rs`, `test/boot/budget.sh` (đếm `.perhart`).
0 dependency mới, 0 `#[ignore]`, 0 ngưỡng bị nới, 0 dòng `agent/{QUEUE,DECISIONS}.md`/`spec/`.
`unsafe` mới **chỉ** trong `kernel/vifast-plat-riscv64` (danh sách đóng D2-17): 2 chỗ đọc symbol
linker (`perhart_range`, cùng khuôn `mmu::sym`), 1 `write_bytes` (`zero_perhart`, cùng khuôn
`core_bridge::init`), 1 `asm!("mv tp")` (`set_kernel_tp`) — đều có `SAFETY`.

## Bổ sung — boot TAY các ảnh ktest (rev-gate chặn `ktest.sh`, ảnh đã build xanh)

`ktest.sh` dựng **đủ 9 ảnh** (`vifast-kbin-ktest-{base,guard,user,pager,proc,exec,ipc,irq,iommu}`)
rồi mới bị rev-gate chặn. Boot tay từng ảnh bằng đúng dòng QEMU của `boot_image()`
(`-icount shift=6 -machine virt,aia=none,aclint=on -cpu rv64 -m 128M -no-reboot`), đếm `ok`/`not ok`
do chính ảnh in và đọc dòng `PANIC` kết thúc **có chủ đích**:

| ảnh | `-smp` | `ok` | `not ok` | dòng kết thúc (đúng thiết kế) |
|---|---:|---:|---:|---|
| `ktest-base` (label `ktest`, 71 TAP) | 1 | **71** | 0 | `PANIC: nested trap (KT-45: trap trong handler = fatal, khong resume)` |
| `ktest-base` | 4 | **71** | 0 | như trên (`harts=4 … per_hart=1`) |
| `ktest-guard` | 1 | 4 | 0 | `PANIC: guard page fault scause=0xf stval=0x80400008` |
| `ktest-user` (U-mode) | 1 | **29** | 0 | `PANIC: KT-67b u-mode pha syscall, invocation, capalloc, IDL va ring xong (29 TAP, 0 fail)` |
| `ktest-user` | 4 | **29** | 0 | như trên + `# trap: hart=0 class=0 scause=0x8` và `class=4 scause=0xd` |
| `ktest-proc` | 1 | **10** | 0 | `PANIC: u-mode fault scause=0xc … from_u=1` (TAP 10 đòi đúng dòng này) |

Đây là bằng chứng **mạnh nhất** cho các TAP mà đợt này chạm: 71 TAP của `ktest-base` gồm trap
lồng/guard/IPI/TLB/SMP-heartbeat (đường `note_trap_frame` + `.trap_stack` per-hart), 29 TAP của
`ktest-user` đi **đúng** đường `enter_loaded_with_root`/`on_u_exception`/`exit_to_kernel` đã sửa
(`tp` restore + `USER_KERNEL_CTX` per-hart). **Vẫn phải** chạy `bash test/boot/ktest.sh 1 1` sau
commit vì cổng còn so từng regex TAP + `-smp` matrix, không chỉ đếm `ok`.
