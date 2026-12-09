# Brief KT-473c — Bộ lập lịch SMP thật + `switch>=1` (S5–S7)

Base: **phải từ nhánh `task/kt473b-gd5` SAU KHI `KT-473b` hợp nhất** (dùng `U_HARTS`/`# smp:`/`trap_owner` của b).
Nguồn: recon `kt473a-design` §4–§5 + `D2-324`. Ngân sách **2,5 h**.

## Việc
1. `proc_boot.rs`/`build_rig`: gọi `tcb_set_affinity(tcb, (1<<n_harts)-1)` rồi `tcb_set_home(tcb, home)` **TRƯỚC**
   `start_tcb` (sai thứ tự ⇒ `IllegalOperation` im lặng; `TcbCore::EMPTY` có `home=0 affinity=1`).
2. `main.rs`: hart phụ gọi `proc_rt::run_hart(&PLATFORM, hart)` thay `park_forever` (chờ `smp::PHASE_RELEASED`).
3. `proc_rt.rs`: thêm `pick_and_run(hart, slot_of)` — `m.dispatch(hart)` (đã `preempt_current` + pick-có-budget +
   `Running{hart}`), rồi `set_active_slot`/`bind_core_tcb`/`apply_ipc_return`/`run_task`/`saved_tf`; `match stop`
   như `turn()`. Bỏ `transition_tcb(Running{hart:0})` khỏi đường sản phẩm; giữ `turn()` cho ktest/pager.
4. **Priority** (nguyên nhân `refuse=1`): hạ priority `T_KERN`/`T_VICTIM` (hoặc không `start_tcb`) và nâng
   priority luồng con (`u1b-demo.rs` `ThreadConfig.priority 0→5`) để cùng hart có ≥2 TCB U-mode cạnh tranh.
5. Nếu IPI/IRQ không vào được U-mode: bật `sie.SSIE` trong khung U-mode (`user.rs:334-342`, `main.rs:346-354`).
6. Runner mới `test/boot/product-smp.sh` (`-smp 1`, `2`, `4`): bắt `# smp: u_harts>=2`, `switch>=1`, `refuse=0`,
   `# tlb: .*acks>0`, `# product halt: shell_exit=0`, 0 `PANIC`; in cả ca 1-hart (`u_harts=1`) chống hồi quy.
   Nối cổng: `bin/lib/steps_gate.sh` `step_product_smp`, `bin/lib/gate.sh` `lane_step sau6 93`, `bin/lib/consts.sh`
   `GATE_FAST_EXTRA_EXPECTED` 35→36 (T2 **88/88**), `V2_T2_ONLY_STEPS` nếu QEMU nặng.
7. Ca âm `--negative single-hart` (ép `home=0`) ⇒ runner phải ĐỎ ở `u_harts>=2`.

## Bẫy
- `.perhart` đã có từ b; đừng khai lại. Không đụng `mmu.rs`/`linker.ld` ngoài phần của b.
- `qemu -smp N` phải khớp số hart mà `plat` khởi động (`smp::secondary_setup`).
- TAP cũ (`ktest_base` mục 16) vẫn phải xanh.

## Bàn giao
stage (hook chặn commit) + báo T0 nguyên văn, số liệu `u_harts/switch/refuse` ở 3 cấu hình, log runner, rủi ro.

## BỔ SUNG (từ `KT-473b`, 2026-12-09 19:10) — bắt buộc xử lý trong `KT-473c`
- **`SYSCALL_TCB/NR/ARGS/ACTION` vẫn là scratch TOÀN CỤC** (chỉ `SYSCALL_SAVED_SP` đã per-hart ở `KT-473b`).
  Hai hart cùng dispatch sẽ đè nhau ⇒ **phải per-hart hoá** (hoặc cấm dispatch song song bằng cách chỉ để hart chạy U-mode luân phiên — nhưng DoD cần `u_harts>=2` nên phải per-hart).
- **`RANGE_SLOTS`** (bảng dải VA 6 ô) vẫn **chung** ⇒ tác vụ song song cần ô khác nhau hoặc bảng per-hart.
- `# trap: hart=` đã đúng trên `-smp 4` kể cả hart boot 1/2/3 (đã chứng minh ở b), nên `pick_and_run(hart)` có thể tin `tp`/frame.
- `.perhart` = 23.520 B; đừng khai lại section; `init_perhart` sentinel đã có (giữ nguyên).
