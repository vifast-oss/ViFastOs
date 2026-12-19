# KT-857 — deadline per TCB cho `RecvTimeout` (16) + idle `wfi`/wake (2026-12-19)

Worktree: `/Users/mps/dvchd/wt-kt857` — nhánh `task/kt857`, base `59e16673c` (+ KT-856).
Phạm vi: kernel core + platform riscv64 + test host; **KHÔNG** sửa `spec/`, **KHÔNG** mở 17
`WaitTimeout`, **KHÔNG** commit/push, **KHÔNG** chạy T2.

## Trạng thái

- [x] Core: deadline per TCB, `recv_timeout`, `expire_deadlines`, `take_tcb_timeout`,
      `has_runnable_tcb`, syscall 16 `RecvTimeout`.
- [x] Luật D2-389: message/Notification thắng deadline; hết hạn ⇒ `Timeout` 16, `value = 0`;
      Exit/Abort/Dead xoá deadline; gửi sau timeout không bị nuốt; 0 B heap/Vec thêm.
- [x] Host tests đỏ-trước → xanh; façade/logic/sim tests xanh; fmt/clippy/rules xanh;
      3 arch `cargo check` xanh (theo package kbin từng arch).
- [x] Platform riscv: trả `Timeout` 16 ở `apply_ipc_return`; timer 100 Hz quét deadline;
      `wfi` ở vòng chờ RX/IRQ/rảnh; thức bằng timer 100 Hz (root review đã bỏ IPI `Wake` trực tiếp
      trong arch vì `check-wake-paths` cấm kênh wake riêng — xem ghi chú cuối).
- [ ] **NỢ**: chưa chạy QEMU boot (kể cả SMP idle/wake bắt buộc của D2-389); chưa đo CPU idle;
      chưa có test U-mode thực gọi `RecvTimeout` (thuộc KT-858).

## Thiết kế (0 B tăng footprint)

`TcbCore.exit_code: Option<u64>` (16 B) được thay bằng:

| trường | cỡ | ý nghĩa |
|---|---|---|
| `exit_value: u64` | 8 B | mã thoát thô |
| `deadline_ns: u64` | 8 B | deadline **tuyệt đối** ns, `0` = không có; cùng đồng hồ `now_ns`/`ClockRead` |
| `exit_code_set: bool` | 1 B | nhồi vào đệm cuối sẵn có của `TcbCore` |
| `timed_out: bool` | 1 B | cờ `Timeout` chưa tiêu, nhồi vào đệm cuối |

`TcbData = 824 B`, `TcbCore <= 496 B`, `Machine = 181424 B` — pin lại trong
`kt857_khong_tang_kich_thuoc` và toàn bộ test pin cũ vẫn xanh. API công khai `TcbInfo.exit_code`
/ `TcbSnapshot.exit_code` giữ `Option<u64>`.

- `Machine::recv_timeout(tcb, ep, reply, deadline_ns)` (trong `core_ipc/recv.rs`) = thân chung với
  `Recv`; Notification đi `notification_wait_with_deadline`. Có message/word sẵn ⇒ giao ngay,
  không gắn deadline. Chặn ⇒ gắn deadline **sau** khi vào trạng thái chờ (đường lỗi không để rác).
- `state_write::write_state`: vào/rời `BlockedOnRecv`/`BlockedOnNotification`/`BlockedOnAddress`
  hoặc tới `Inactive`/`Dead` ⇒ xoá `deadline_ns` + `timed_out`; `Ready → Running` **giữ**
  `timed_out` cho nền tảng tiêu một lần.
- `Machine::expire_deadlines(now_ns)` (`core_deadline.rs`): quét object TCB sống, `deadline != 0
  && deadline <= now` ở trạng thái chờ ⇒ `unlink_tcb_queues` (gỡ waiter Endpoint/Notification,
  không tiêu message) → `wake_from` (Ready) → `timed_out = true` + `last_ipc_error = Some(Timeout)`
  → `sched_after_op(true)` nếu có hết hạn. Deadline lệch ở trạng thái không chờ bị dọn phòng thủ.
- Syscall 16 (`syscall.rs`): dùng `do_recv` chung với 3 `Recv`; `a2 = timeout_ns` tương đối,
  deadline = `env.now_ns().saturating_add(timeout_ns)`, `0` = vô hạn (như `Recv`). `17` vẫn
  `RangeError` 19. `SYS_RECV_TIMEOUT` tái xuất từ `vifast_abi` sinh từ spec, façade riscv re-export.
- Nền tảng riscv: `apply_ipc_return` gọi `take_tcb_timeout` **trước** `notif`/`ipc_area`; nếu có
  ⇒ `a0 = 16`, `a1..a6 = 0`, return. Timer `Event::Timer` gọi `expire_deadlines(now_ns)` **sau**
  `on_timer_u` (để tick/preempt thấy đúng TCB vật lý). `SYS_MAX = 17` để ghi sổ nr 16.

## Idle `wfi` + wake

- `vifast_plat_riscv64::wfi()` (vùng unsafe đóng `kernel/vifast-plat-*`): `wfi`, không chạm bộ nhớ.
- `proc_rt::rx_window`: chỉ `wfi` khi `Machine::has_runnable_tcb() == false` (mọi tác vụ chặn);
  còn việc thì giữ quay ngắn như cũ. Mỗi lần thức kiểm lại runnable; UART IRQ/timer/IPI đánh thức.
- `proc_irq::wait_window` (chờ ngắt thiết bị) và vòng rảnh `run_hart` (hart không giữ tác vụ)
  dùng `wfi`; đều đã bật `SIE` + timer/IPI trước đó.
- `core_bridge::with_machine`: **không** phát IPI `Wake` trực tiếp từ arch. Bản đầu của KT-857
  có phát `IpiKind::Wake` khi còn thư core chéo hart, nhưng `check-wake-paths --strict` báo
  `E_ARCH_WAKE`/`E_ARCH_DOORBELL` (arch tự tạo kênh wake riêng). Hart đang `wfi` thức bằng timer
  100 Hz (và các IPI shootdown đã có), rồi vòng ngoài `process_mail`/`dispatch` xử lý thư; không mất
  wake, trễ tối đa một tick. Root review đã bỏ khối này và `pending_mail_mask` để giữ đúng luật N7.
- **Chưa** đổi `wait_drain` của hart giữ procsrv (`IDLE_WAIT_TICKS` 1 ms vẫn quay) — để lại đo/tối
  ưu ở KT-858; chưa đổi `park_forever`.

## Tệp đã sửa

Core: `lib.rs`, `spec.rs`, `syscall.rs`, `tcbdata.rs`, `state_write.rs`, `core_deadline.rs` (mới),
`core_ipc/recv.rs`, `core_ipc/reply.rs`, `core_sync.rs`, `core_tcb/configure.rs`,
`configure_tests.rs`, `resume_tests.rs`, `suspend_tests.rs`, `kt857_tests.rs` (mới).
Riscv: `vifast-plat-riscv64/src/{lib,user,user_run,core_bridge}.rs`,
`vifast-plat-riscv64-logic/src/user.rs`, `vifast-plat-riscv64-logic/tests/user.rs`,
`vifast-kbin-riscv64/src/{proc_rt,proc_irq}.rs`.
Sim: `sim/vifast-sim/tests/kt62_syscall.rs` (16 hết fail-closed RangeError 19; cap sai kiểu ⇒ 2).

## Bằng chứng lệnh (thực chạy trên worktree này)

Đỏ-trước (test viết trước khi cài, code cũ chưa có API):

```text
$ cargo test --manifest-path kernel/Cargo.toml -p vifast-core --lib kt857
...
error[E0599]: no method named `recv_timeout` found for struct `Machine` ...
error[E0599]: no method named `expire_deadlines` found ...
error: could not compile `vifast-core` (lib test) due to 32 previous errors
```

Xanh hiện tại:

```text
$ cargo test --manifest-path kernel/Cargo.toml -p vifast-core --lib
test result: ok. 327 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.12s

$ cargo test --manifest-path kernel/Cargo.toml -p vifast-core --lib kt857
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

$ cargo test --manifest-path kernel/Cargo.toml -p vifast-plat-riscv64-logic
# user 10, host 14, iommu 5, ipi 12, mmu 8, plic 12, smp 9, timer 12, tlb 11, watchdog 5 — tất cả 0 failed
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

$ cargo test --manifest-path sim/vifast-sim/Cargo.toml --test kt62_syscall
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

$ cargo check --manifest-path kernel/Cargo.toml --workspace --target riscv64gc-unknown-none-elf
Finished `dev` profile [unoptimized + debuginfo] target(s) in 3.92s

$ cargo check --manifest-path kernel/Cargo.toml -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --features product-smp
Finished `dev` profile [unoptimized + debuginfo] target(s) in 19.57s
$ cargo check --manifest-path kernel/Cargo.toml -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --features product-desktop
Finished `dev` profile [unoptimized + debuginfo] target(s) in 31.05s

$ cargo check --manifest-path kernel/Cargo.toml -p vifast-kbin-aarch64 --target aarch64-unknown-none
Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.02s
$ cargo check --manifest-path kernel/Cargo.toml -p vifast-kbin-x86_64 --target x86_64-unknown-none
Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.01s

$ cargo fmt --manifest-path kernel/Cargo.toml --all -- --check
FMT_OK

$ cargo clippy --manifest-path kernel/Cargo.toml -p vifast-core --lib --tests -- -D warnings
Finished `dev` profile [unoptimized + debuginfo] target(s) in 4.27s
$ cargo clippy --manifest-path kernel/Cargo.toml -p vifast-plat-riscv64 -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf -- -D warnings
Finished `dev` profile [unoptimized + debuginfo] target(s) in 2.90s
# (chỉ còn cảnh báo manifest có sẵn: unused dependency vifast-ring)

$ ./bin/vifast rules
rules: PASS (/Users/mps/dvchd/wt-kt857)
```

Lưu ý: `cargo check --workspace --target aarch64-unknown-none` không dùng được vì workspace gồm cả
`vifast-plat-riscv64` (asm riscv); đã kiểm từng package kbin aarch64/x86_64. Không chạy
`./bin/vifast gate --fast`/T2.

## Rủi ro / nợ mở

1. **QEMU + SMP idle/wake**: chưa boot ảnh nào sau sửa; chưa chứng minh `wfi` không treo vòng
   RX/IRQ, chưa đo CPU idle (ngưỡng `<30%` thuộc KT-858). Root cần T2 + harness `dm18-idle.sh`;
   wake chéo hart dựa vào timer 100 Hz sau khi bỏ IPI `Wake` trực tiếp trong arch.
2. `proc_rt.rs` còn **13 dòng** tới trần R1 1500 — thêm code vào đây phải tách tệp.
3. `wait_window` giờ `wfi` vô điều kiện: chỉ an toàn khi `timer::init` đã bật `STIE` và external
   gate bật `SIE`; mọi call-site hiện tại (product/run_device_srv_irq) đều thoả, nhưng test QEMU
   cần xác nhận ảnh ktest nào gọi nó.
4. `with_machine` phát IPI mỗi lần thả BKL còn `MailboxMsg` chưa drain; nếu hart đích chưa online
   sẽ có log `# ipi: hart N chua online` (không fatal) — theo dõi trong T2.
5. Deadline hết hạn tại `now == deadline` được coi là hết hạn (đúng biên "tới deadline");
   độ phân giải thực là tick 100 Hz (10 ms). Chưa có test U-mode thực; KT-858 cần test
   `RecvTimeout` từ user + message-vs-deadline trên QEMU.

## Cập nhật KT-858 (2026-12-19) — `wfi` chưa từng vào trên ảnh `profile-general`

- Boot QEMU ảnh base `2baeebeb` (sạch, `product-desktop`; log
  `agent/JOURNAL/kt858-baseline-kt855-20261219.log`): idle 3 cửa sổ CPU **94.94/94.54/95.46 %**,
  ring trace `poll_gateway_est_per_s(2x_cycle)=340.013`; `ps` cho procsrv & victim `Ready`
  (log `kt858-ps-tcb-20261219.log`). Nghĩa là `rx_window` **không bao giờ** vào nhánh `wfi`.
- Nguyên nhân (đủ 5 nguồn): `build_rig` vẫn `start_tcb` `T_VICTIM`/`T_KERN` trên
  `profile-general`; `T_KERN` còn bị `nb_recv`→`ensure_started` kéo `Ready` mỗi vòng;
  `procsrv` (`NBRecv`×2+`Yield`) và `netsrv` (`poll_network`+`NBRecv`+`Yield`) luôn `Ready`;
  `termsrv`+`shell` busy-poll `get` (END ngay) ~170 get/s.
- KT-858 đã sửa: `proc_rt` bỏ start + park `T_KERN`/`T_VICTIM` trước `rx_window`, chấp nhận
  `procsrv` `Blocked`/`None`; `procsrv`/`netsrv`/`termsrv` dùng `RecvTimeout` (16), `termsrv`
  giữ `get` rỗng sau END đầu để shell chặn trên `Call`. Đo lại (`dm18-idle.sh`): idle CPU
  **4.10/4.31/4.09 %** (median 4.10 %), `polls_per_s=7.10`, `get_reqs_per_s=0.03`,
  `recv_timeouts_per_s=6.17`; boot 1217 ms. Chi tiết + hồi quy (spawn 93/93, net-listen 15/15,
  guest-ws-direct 12/12, desktop-mouse 15/15, product-smp 56/56): xem
  `agent/JOURNAL/kt858-dm18c-20261219.md`.
- Nợ còn: Mission `product-all` (không `profile-general`) vẫn start T_VICTIM/T_KERN nên chưa
  `wfi` (không thuộc phạm vi KT-858); aarch64/x86_64 giữ `NBRecv`+`Yield` vì chưa cài
  `RecvTimeout` (`HAS_RECV_TIMEOUT=false`).
