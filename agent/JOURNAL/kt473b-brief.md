# Brief KT-473b — per-hart hoá trạng thái U-mode + hart trên trap entry (S1–S4)

Nguồn: recon `kt473a-design` (đọc mã tại `cac87a50`) + `D2-324`. Base worktree: `761a2535` (nhánh
`task/kt473b-gd5`, slot 1). Ngân sách: **2,5 h**. DoD: `-smp 1/2/4` xanh, `# trap: hart=` đúng mọi
loại trap, `# perhart: bytes>0`, **Δ`.bss` = 0**, 0 PANIC. **Không** chạm priority/`switch` (để `KT-473c`).

## S1 (20') — probe, 0 đổi hành vi
- `pub static U_HARTS: AtomicU64`; set bit trong `enter_loaded_with_root` (`plat-riscv64/src/user.rs`).
- In cạnh dòng `# preempt:` (`kbin-riscv64/src/proc_rt.rs`, vùng in lúc halt):
  `# smp: u_harts=<popcount> switch=<n> u_timer=<n> preempt=<n> ret=<n> refuse=<n> next=<tcb|-1>`
  và `# perhart: base=0x… stride=0x… bytes=<n>`.
- `test/boot/budget.sh`: đếm thêm `.perhart` (3 dòng).
- **Đo đỏ-trước** trên cây hiện tại: `u_harts=1`, `switch=0`, `refuse=1` → lưu
  `agent/JOURNAL/kt473b-red-before.log` (dùng ảnh product-general, `-smp 2`).

## S2 (45') — `.perhart (NOLOAD)` + per-hart static
- `kbin-riscv64/linker.ld`: `.perhart (NOLOAD) : ALIGN(64) { __perhart_start = .; KEEP(*(.perhart)); __perhart_end = .; }`
  đặt **sau `.corespace`, trước `ALIGN(2M)`** (giữ trong leaf 2 MiB `kernel_rwx`).
- Zero `.perhart` tường minh lúc boot (như `core_bridge::init` zero `.corespace`) — NOLOAD **không** tự zero.
- Per-hart hoá (đọc hart = `tp` **trong S-mode**, đã đúng ở mọi cửa vào sau S3):
  - `user.rs`: `ACTIVE_SLOT`, `CORE_TCB`, `STOP_KIND/STOP_CODE/STOP_TCB` → `[_; MAX_HARTS]`, `link_section = ".perhart"`.
  - asm `USER_KERNEL_CTX`: `.section .perhart`, `.space 128*MAX_HARTS`; trong `user_enter`/`user_exit_resume`
    thêm `slli t1, tp, 7; add t0, t0, t1`.
  - `tf_store.rs`: `SAVED_TF[hart]`.
  - `fpu.rs`: `CURRENT_TCB[hart]` (**static thứ 7** — tài liệu KT-473 cũ bỏ sót).
- Xanh `-smp 1`: `bash test/boot/ktest.sh 1 1` (9/9), `product-riscv64` (75/75), `persist-umode`.

## S3 (40') — một cửa trap suy hart từ `sp`
- `plat-riscv64/src/mmu.rs`: `pub fn trap_owner(frame: u64) -> Option<usize>` dùng `HART_AREA_BYTES`,
  `HART_STRIDE`, `HART_TRAP_STACK_OFFSET/BYTES` (mirror `guard_owner`; chia hằng ⇒ `mulhi`).
- `plat-riscv64/src/lib.rs` `trap_dispatch`: nếu `!from_supervisor` ⇒ `hart = trap_owner(tf)` (fail-closed:
  `report_hart_underivable` + in `# trap: hart=none`, **không** đoán); `user_tls::set_kernel_tp(hart)`
  (vá luôn IPI/PLIC đang đọc `tp` user); `smp::note_trap_frame` cho **mọi** loại trap.
- In `# trap: hart=<n>` khi `KTEST`/debug; TAP `.trap_stack/guard` phải vẫn xanh.

## S4 (50') — `preempt::{REG,FRAMES}` per-hart
- `REG: [[Reg; SLOTS]; MAX_HARTS]`, `FRAMES: [[TrapFrame; SLOTS]; MAX_HARTS]` (~18,4 KiB NOLOAD ở `.perhart`).
- Thêm tham số `hart` cho `khe_for/slot_tcb/slot_of/store/load` (private); `register/seed/mirror/on_timer_u/switch_to`
  giữ **nguyên chữ ký công khai**, tự suy hart bên trong.
- Giữ nguyên 14 call-site `ktest_*` + `proc_pager`/`proc_namesrv`/`proc_netsrv` (0 dòng đổi).

## Bẫy
- `.perhart` quên `link_section` ⇒ `.bss` phình ~20,5 KiB (budget bắt; phải **Δ=0**).
- `NOLOAD` không zero ⇒ `preempt::REG[hart].seeded` rác ⇒ `sret` vào frame rác ⇒ PANIC khó chẩn đoán.
- `USER_KERNEL_CTX` là **hart id của kernel** (`user_tls`); đổi layout phải đồng bộ cả 2 phía asm.
- Không đụng `mmu.rs` ngoài `trap_owner` (tránh xung đột `KT-456` đã merge); không đụng `linker.ld` ngoài `.perhart`.

## Bàn giao
`git add` + stage (hook chặn commit, **không** tự đặt `VIFAST_ROLE`), báo: tệp staged, T0 nguyên văn,
số liệu QEMU `-smp 1/2/4` (`u_harts`, `# trap: hart=`, Δ`.bss`), rủi ro, việc Lead chạy sau hợp nhất.
