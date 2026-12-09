# KT-473c — Bộ lập lịch SMP thật (`u_harts>=2`, `switch>=1`, `refuse=0`)

Base `6a2f6cd5` (`KT-473b` đã hợp nhất), nhánh `task/kt473c-gd5`, worktree `/private/tmp/vifast-wt/1`,
target dùng chung `/Users/mps/dvchd/ViFastOs/target-task/slot-1`. Nguồn: `agent/JOURNAL/kt473c-brief.md`
+ `D2-324`/`D2-326`. Ngân sách 2,5 h.

## Đỏ-trước (base `6a2f6cd5`, ảnh `product-general`, `-smp 2`, `run /u1b-demo.elf`)

```
# smp: u_harts=1 switch=1 u_timer=585 preempt=1 ret=0 refuse=0 next=110
# tlb: remote=1 shootdowns=45 targets=45 tlb_shootdown_acks=45 timeouts=0 busy=0
# product halt: shell_exit=0
```

Khác kỳ vọng brief (`switch=0 refuse=1`): trên ảnh này `switch=1` **đã có sẵn** — `turn()` cấp lượt
cho TCB dự phòng của `proc_exec` (`KT-434`) nên khi luồng `spin` bị cắt lượt, `dispatch` chọn được
TCB **đã đăng ký khe preempt**. Cái thiếu đúng là `u_harts=1`: chỉ hart boot `sret`.
`refuse=0` vì T_VICTIM/T_KERN không thắng hàng ở thời điểm cắt lượt (khác recon `KT-471`).
Đợt này vì vậy tập trung vào **hart thứ hai xuống U-mode thật**, giữ `switch>=1 refuse=0`.

## Thay đổi

1. **`proc_rt` — hart thứ cấp (`run_hart`)**: `run()` sau `proc_boot::boot` + arm timer/TLB, nếu ảnh
   `product-smp` có hart khác hart boot online (`procsrv_ap_hart`) thì **chuyển** `Task` + object TCB
   `procsrv` vào `static PROCSRV_RT: McsLock<Option<(Task, ObjId)>>`, đặt `RT_READY`, `smp::release()`.
   `run_hart(platform, hart)` (thay `park_forever` trong `rust_secondary_main`): chờ `release` **có
   drain IPI**, arm nguồn ngắt của hart mình (`timer::init`, `plic::disable_external`,
   `ipi::enable_ipi` = `sie.SSIE`); hart giữ `procsrv` chạy vòng
   `process_mail(hart)` → **`dispatch(hart)`** → `set_active_slot`/`bind_core_tcb`/`apply_ipc_return`/
   `run_task`/`saved_tf`, `match stop` như `turn()`; hart không có tác vụ chỉ drain IPI (0 BKL).
   `turn()` đổi `Running{hart: 0}` → hart thật (`smp::hart_index()`); giữ `turn()` cho BSP/ktest/pager.
2. **home/affinity**: `build_rig` và TCB dự phòng `proc_exec` theo thứ tự
   `tcb_set_affinity(mask online, chứa home cũ 0)` → `tcb_set_home(hart)` → **thu hẹp affinity còn
   đúng hart home** → `start_tcb` (sai thứ tự ⇒ `InvalidArgument`; không thu hẹp ⇒ `push_step` di
   trú TCB `Ready` sang hart 2/3 của `-smp 4`). Ảnh `product-smp` **không** `start_tcb`
   `T_VICTIM`/`T_KERN` (không có ảnh U-mode ⇒ `Ready` vĩnh viễn ⇒ `refuse++`).
3. **`pin_tcb_home`** (mới): TCB do module phụ dựng (`fs_qemu`, `netsrv`, `namesrv`, probe, device
   srv) có `home = 0` mặc định và `start_tcb` **trước** lượt `turn()` đầu; nếu hart boot ≠ 0 thì
   `turn()` trên hart thật trả `IllegalOperation` (đo được: `-smp 4` boot=2 ⇒ `probe_stop=none`,
   `fs khong san sang`). Hàm tìm **self-cap** `TCB_SLOT_SELF` trong cspace của TCB rồi ghim
   `home/affinity` về hart đích; `turn()` ghim về hart đang chạy, nhánh "TCB lạ" của `run_hart`
   (AP `dispatch` nhặt hộ) `tcb_yield` rồi ghim về **hart boot** để vòng BSP nhận lại.
4. **`Machine::current_hart` = hart thật** (`core_bridge::with_machine`): trước bản vá chỉ test đặt;
   sản phẩm để **0** ⇒ trên hart boot ≠ 0, `wake`/`wake_from` coi mọi TCB `home != 0` là chéo hart
   và post **lặp** `MailboxMsg::Wake` (hộp đầy ⇒ `Busy` ⇒ client `NBSend` thử lại ⇒ **gửi trùng
   request**, reply lệch nhịp — đo được `# shell: stat path=/u1b-demo.elf kind=0 size=13`, rồi
   `run err=7`/`fs khong san sang`), `tlb_flush` cũng gán caller sai hart. Đây là **gốc** của lỗi
   "chỉ hỏng khi hart boot ≠ 0"; sửa xong: 8/8 lần boot `-smp 4` (boot 0/1/2/3) đều xanh.
5. **`on_timer_u` fail-closed** (`preempt.rs`): nếu TCB core trả về (`report.preempted`) **khác**
   TCB đang chạy vật lý (`user::core_tcb()`) — cửa sổ sau `Tcb.Resume` — thì **không** `switch_to`
   (frame khe có thể cũ ⇒ chạy lại syscall không idempotent); lưu trapframe hiện tại rồi trả CPU về
   scheduler (`Stop::Preempt`). Không đổi nhánh switch hợp lệ (đo: `switch=1` giữ nguyên).
6. **`core_bridge::with_machine`** — chờ BKL bằng `lock_irqsave_bounded` + `ipi::drain_current()`
   giữa các lượt (hart giữ BKL chờ ack TLB không được đứng chờ BKL với `SIE=0`).
7. **`.perhart` tàn dư** — `user.rs`: `SYSCALL_TCB/NR/ARGS/ACTION` → mảng `MAX_HARTS`, hart đọc từ
   `tp` trong asm (bỏ `STACK_HART`); `ipc_buffer::PENDING_IPC_BUFFER` → `[AtomicU32; MAX_HARTS]`.
   `RANGE_SLOTS` **giữ** bảng theo **ô**: hai hart chạy hai tác vụ khác ô (procsrv ô 0 / shell ô 1),
   `UserRanges` atomic read-only trong lúc chạy ⇒ không cần bảng per-hart.
8. **Feature/runner** — `product-smp = ["product-all","profile-general"]` + `smp-single-hart`
   (ca âm). `test/boot/product-smp.sh` boot `-smp 1/2/4` tuần tự với `run /u1b-demo.elf` (luồng
   `loop {}` thật ⇒ có ca cắt lượt), kiểm `u_harts/switch/refuse/# tlb/shell_exit/PANIC`; ca
   `--negative single-hart` đòi `u_harts=1` (phép kiểm dương **phải ĐỎ**). Cổng:
   `step_product_smp`, `lane_step sau6 93`, `GATE_FAST_EXTRA_EXPECTED 35→36`,
   `V2_T2_ONLY_STEPS` +1 (`T2_ONLY_STEPS_EXPECTED 16→17`).

## Đo cuối (QEMU thật, ảnh `product-smp`, tuần tự 1 QEMU/lúc)

| `-smp` | boot hart | `u_harts` | `switch` | `refuse` | `# tlb:` | PANIC |
|---|---|---|---|---|---|---|
| 1 | 0 | **1** | 1 | 0 | `remote=0 shootdowns=0 acks=0 timeouts=0` | 0 |
| 2 | 0 | **2** | 1 | 0 | `remote=1 shootdowns=45 acks=45 timeouts=0` | 0 |
| 4 | **1** | **2** | 1 | 0 | `remote=1 shootdowns=45 acks=135 timeouts=0` | 0 |
| 2 (ca âm `smp-single-hart`) | 0 | **1** | 1 | 0 | `remote=1 shootdowns=45 acks=45 timeouts=0` | 0 |

`product-smp.sh --negative single-hart`: **checks=36 fails=0**, `rc=0`. Bộ 6 lần boot `-smp 4` ghi
được boot hart **0/3/1/2/1/1** + 8 lần lặp lại: **14/14** đều `u_harts=2 switch=1 refuse=0
timeouts=0`; ca âm `u_harts=1 < 2` (ĐỎ đúng).

## T0

- `cargo test -p vifast-core -p vifast-sim`: PASS — 9 suite, 0 failed, tổng 39 test (suite lâu nhất 28 s).
- `./bin/vifast check`: exit 0 (52 bước + TỔNG), log `/tmp/kt473c-check3.log` (lần 2 đỏ `E_ARCH_WAKE` do
  **chú thích** nhắc tên gói đánh thức của core; đã đổi câu chữ, không đổi mã).
- `bash test/boot/product-riscv64.sh`: **checks=75 fails=0** (chạy lại trên mã cuối); rev-gate **TỪ CHỐI ĐO**
  (KT-86/D2-125.3) vì cây **bẩn** (`dirty=1`) — như `KT-473b`; Lead chạy lại sau commit.
- `bash test/boot/ktest.sh 1 1`: rev-gate từ chối **trước** khi đo (cùng lý do dirty) — không có
  9/9 trên cây bẩn; Lead chạy sau commit.

## Rủi ro

1. `switch=1` đúng bằng ngưỡng (`>=1`) trên mọi cấu hình; ca cắt lượt dựa vào luồng `loop {}` của
   `u1b-demo` (đã có) và priority shell 5 < TCB con 5 (FIFO sau shell) — đổi priority có thể làm
   `switch=0`.
2. `u_harts=2` phụ thuộc `procsrv` chạy được trên AP; nếu bring-up `-smp 4` chỉ online 1 hart thì
   runner đỏ ở `u_harts` (fail-closed, không che).
3. `current_hart` nay đổi theo hart thật: hành vi `wake`/`publish`/`tlb_shootdown` **đúng hart** hơn
   trước; ktest chạy `-smp 4` boot ≠ 0 có thể thấy `targets` khác (cùng **số** target) — Lead soi
   T2 nếu TAP pin số tuyệt đối.
4. `RANGE_SLOTS` vẫn chia sẻ theo ô (không per-hart) — hai hart chạy hai tác vụ khác ô nên không
   giẫm bảng; nếu sau này hai hart cùng một ô thì phải per-hart (ngoài phạm vi đợt này).
