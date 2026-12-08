# KT-471 — Ngắt Timer Preemption thật cho U-mode (GĐ 5 Core, Đợt 2 Slot 1, Tường #2a)

**Nhánh**: `task/kt471-gd5` (worktree `/private/tmp/vifast-wt/1`), base `6f08d1f1`.
**Phạm vi**: `D2-321` → `Event::Timer` trừ budget `SchedContext` (`Machine::tick_hart`) →
`preempt_current` + `dispatch` → **đổi trapframe/`satp`** sang TCB kế (hoặc trả CPU về scheduler
S-mode khi không ai chạy được). 0 chạm `spec/`, 0 phụ thuộc mới, 0 `unsafe`/`asm!` mới.

## Cơ chế (một đường)

| Tầng | Tệp | Việc |
|---|---|---|
| core | `vifast-core/src/core_sched.rs` | `Machine::tick_hart(hart, ticks) -> TickReport` (`TickOutcome::{Idle,NoSched,Charged,Preempted}`): trừ budget SC của TCB `Running{hart}`; cạn ⇒ `dispatch(hart)` (tự `preempt_current`). Test: `kt471_tests.rs` (4 ca, gồm ca **đỏ-trước** bản chưa preempt) |
| plat | `vifast-plat-riscv64/src/user/preempt.rs` (**mới**) | khe trapframe per-TCB (`FRAMES`), `register`/`seed`/`mirror`, `on_timer_u(tf)`: `store` frame hiện tại → `switch_to(next)` (frame + `satp` + ô + TCB gắn syscall + TLS + FPU) → `U_SWITCH`; không có TCB kế / chưa từng chạy U-mode ⇒ `Stop::Preempt` (`save_tf` + `exit_to_kernel`) |
| plat | `lib.rs` (`Event::Timer`), `user.rs`, `user_run.rs`, `tf_store.rs`, `user/trap.rs` | nối handler khi `!saved.from_supervisor()`; `arm(true)` giữ `SPIE=1` ⇒ **`sret` đặt `SIE=1`** trong U-mode (chỉ timer: `sie.SEIE=0`); `Stop::Preempt` (mã dừng 6); `stop_tcb()` ghi sổ **đúng** TCB đã dừng khi preemption đổi ngữ cảnh |
| kbin | `proc_rt.rs`, `proc_exec.rs`, `proc_netsrv.rs` | arm ở vòng chạy chính (không phải helper thiết bị): `enable_multitask` + `timer::init()` (ảnh sản phẩm **tắt** timer sau bằng chứng boot) + `disable_external` (đóng cổng S-mode); SC product/bundle = `8 tick / 1 s`; dòng bằng chứng `# preempt:`; xử lý `Stop::Preempt` (kể cả lượt dừng thuộc **tác vụ khác**) |
| user | `user/u1b-std/src/bin/u1b-demo.rs` | `spin_entry = loop { spin_loop() }` (**0 syscall**) + `log_spin()`: spawn rồi `Yield`; in `# u1b: spin alive ok` **chỉ khi** OS còn cấp được CPU |

## Ca đỏ-trước

* **Core**: `kt471_ban_chua_preempt_lam_doi_cpu_vinh_vien` — bản chưa preempt (chỉ `charge`) keeps
  `hog` `Running` vĩnh viễn; cửa của ca 1 vì thế có răng.
* **QEMU (đo được)**: cùng ảnh, hook arm rơi vào `run_device_srv` (không phải `run()`) ⇒
  `# u1b: spin spawn ok` rồi **treo** (không `spin alive`, không `# product halt`, watchdog 600 s).
  Đúng kịch bản "chưa preempt ⇒ vishell treo".

## Bằng chứng QEMU (1 boot, `-m 128M -smp 1`, ảnh `product-all`, đĩa `vishell.sh`)

```
# u1b: spin spawn ok loop=1 syscalls=0
# u1b: spin alive ok
# preempt: u_timer=619 preempt_u_count=1 switch=0 ret=0 refuse=1
# product halt: shell_exit=0 fault_seen=1 events=2 ... proc_up=1 ... ring_ok=1
```

⇒ `preempt_u_count = 1 > 0`, tác vụ `loop {}` **bị cắt lượt thật**, dòng sau `Yield` của tiến
trình chính vẫn in được, kernel halt sạch `shell_exit=0`, **không** PANIC/watchdog.

## Nợ mở (P0 cho `KT-473`)

`switch=0, refuse=1`: lượt preempt **đầu tiên** rơi vào nhánh fail-closed (`switch_to` trả `false`)
nên OS đi đường "trả CPU về scheduler" — vẫn đúng (không treo) nhưng **đường đổi trapframe/`satp`
ngay trong trap chưa được chạy trên QEMU**. Nghi vấn: `aobj::switch_root` cùng root (2 TCB cùng
ảnh) trả `false`, hoặc khe chưa `seeded` đúng lúc. Việc cần làm: instrument `switch_to` (lý do
`false`), và/hoặc chỉ `switch_root` khi root **khác** root đang hoạt động. `kt471_tests` đã chứng
minh tầng core trả `next = Some(TCB kế)` đúng.

## T0

| Bước | Kết quả |
|---|---|
| `cargo test -p vifast-core` | **298 passed / 0 failed** (gồm 4 ca `kt471`) |
| `cargo test -p vifast-sim` | PASS (2+2+2 suites) |
| QEMU (boot 2 của `vishell.sh`, 1 boot) | `preempt_u_count=1`, `shell_exit=0`, không PANIC |
| `mutants.py --lint` | `mutants=41 ... problems=0` |
| `check-api-boundary.py --ratchet` | `# B1.1: XANH` (0 vi phạm) |
| `check-user-raw-bypass.py` | `0 vi phạm / 85 tệp` |
| `./bin/vifast check` | clippy FAIL đã vá (`assert_eq!(bool, true)` → `assert!`); còn **bước KT-241 api-boundary từ chối vì `kernel/vifast-core/src/lib.rs` đang dirty** (fail-closed theo thiết kế — xanh sau commit / trên cây sạch) |
