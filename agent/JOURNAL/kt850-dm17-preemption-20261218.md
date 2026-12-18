# KT-850 — DM-17: preemption U-mode (chủ lượt giữ Task.tf, park stop+frame) (U5.2; 2026-12-18)

Trạng thái: **REVIEW** (merge `f62fe6c7`; chờ T2/nightly/soak cuối U5.2).
Nhánh `task/kt-850-preempt` (base `2689efa8`): `0862bc37` (test đỏ-trước), `415a32ed` (fix kernel,
5 tệp), `0c5f00ae` (gỡ workaround `D2-381`). Worktree sạch; 0 chạm `spec/`/`agent/`.

## Nguyên nhân gốc (trace `/tmp/kt850/repro3/serial.log`, base + instrumentation tạm)

Timer cắt lượt chủ (procsrv tcb=49) ⇒ `on_timer_u` → `tick_hart` → `switch_to(termsrv tcb=301)`
chạy **ngay trong `run_task` của 49**. termsrv dừng (`Blocked`/`Yield`); `run_task(49)` trả stop/frame
của 301; `turn(49)` gán `task.tf = saved_tf()` = frame 301 ⇒ lượt sau 49 chạy `sepc` của 301 dưới
VSpace của 49 (fault `Execute` 0x400049d4 / treo). Bằng chứng:

```
# kt850: PREEMPT hart=0 cur=Some(49) next=Some(301) phys=Some(49) tf_sepc=0x400000fc
# kt850: SWITCH hart=0 next=301 khe=6 root=0x8140a000 asid=7 frame_sepc=0x400046d4 frame_sp=0x400fc510 active=6
# term: # term: reply err errors=1
# kt850: TURN-MISMATCH turn_tcb=49 stopped=Some(301) stop=blocked saved_sepc=0x40003f96 saved_sp=0x400fc510 task_tf_sepc=0x400000fc task_tf_sp=0x400fff60
```

Phần `reply err`: `switch_to` resume tác vụ vừa được đánh thức từ Blocked mà thiếu `apply_ipc_return`
(a0..a6/MR4..63 cũ).

## Fix

- `OWNER[hart]` (`.perhart`): TCB chủ lượt `run_task`; `switch_to` không đổi.
- Khi timer cắt một tác vụ đang chạy trong trap của chủ → park `Stop`+frame vào khe của nó
  (`parked`/`parked_code`), chủ khôi phục frame/danh tính (`restore_owner`) rồi `run_task` trả
  `Stop::Preempt` (`hand_back`).
- `turn()` và nhánh TCB bundle (`proc_rt`) tiêu stop đã park **trước** khi xét Ready; `settle_stop`
  xử lý Exit/Fault/Yield/Preempt/Blocked như stop thường.
- `switch_to(next)`: nếu `ipc_pending(next)` → `apply_ipc_return(&mut frame,next)` + `flush_pending`
  trước khi bind/sret (trap.rs mark flag khi Blocked).
- Khe preempt không trùng: `khe_for` giữ khe TCB trước khe trống; `clear_khe`+`drop_duplicates`.
- Bằng chứng luôn bật (D2-09): `# preempt: handoff owner=49 other=301 kind=3 code=0` (3 = Blocked,
  2 = Yield) + `# preempt: park ...`/`# preempt: ...`; không đụng counter `# preempt: u_timer/switch/ret/refuse`
  hay `# smp:`.

## Test đỏ-trước (base `2689efa8`, ảnh product-desktop base `inputs=8ee0838fbf7af8c6 dirty=0`)

- `/tmp/kt850/repro1` (unpaced, 6× `yes`): `not ok 7 - resize-burst-120-heap-stable`
  (`# check 7: timeout Ack Resize#28`), `not ok 8/9`, serial `# term: # term: reply err errors=1` —
  3/9, treo.
- `/tmp/kt850/repro2`: `RateLimited` ở action 31 khi còn nghỉ 10,5 s — cửa sổ rate thật 120 tick
  × 10 Hz = 12 s (đã sửa khoảng nghỉ test 12,5 s; không nới ngưỡng nào; `Policy::new(120)`).
- `test/boot/dm17-preempt.sh` giờ là alias của `term-resize.sh` (unpaced mặc định).

## Xanh unpaced (ảnh product-desktop; cuối cùng `HEAD=0c5f00ae dirty=0`, `inputs=c465d317fcc7d2fb`)

- `dm17-preempt.sh` dưới 10 tiến trình `yes` (1 QEMU): z1/z2/z3 = **9/9 cả 3**; check7
  `120 resize (5 đợt × 24) → Ack đủ; heap 28453 → 28453/65536 (0 tăng); QEMU sống; 0 PANIC`;
  `reply err`/`u-mode fault`/`PANIC` = 0; handoff = 48/15/18.
- Trên kernel cuối: **8/8 lượt** (v1–v5 + z1–z3) 9/9, ít nhất 1 lượt dưới tải mạnh; handoff 5–48.

## Hồi quy (ảnh product-desktop cùng kernel `415a32ed`, worktree dirty=5; test trước commit `0c5f00ae`)

- `term-resize.sh` paced (còn workaround 120 ms) 9/9, 0 lỗi; `editor.sh` **15/15**; `desktop-sync.sh` **16/16**;
  `guest-ws-direct.sh` **12/12**; `desktop-actor-roles.sh` **checks=6 fails=0**;
  `desktop-lease-timeout.sh` **5/5**.
- `product-smp.sh --image ... --negative single-hart`: **checks=56 fails=0**; `smp=1..8:
  switch=1 refuse=0`, `u_harts=2` cho 2/4/8, capacity 8 hart boot=5 present=0xff online=0xff
  started=0xdf timeout=0.
- Host `cargo test --manifest-path kernel/Cargo.toml -p vifast-plat-riscv64-logic`: **97 passed, 0 failed**
  (12 test binaries). `./bin/vifast rules` PASS; `cargo fmt --all -- --check` rc=0; clippy phạm vi
  (`-D warnings`): `vifast-plat-riscv64 --features user/desktop`, `vifast-kbin-riscv64 --no-deps`
  product-general/product-smp rc=0.

## Tệp

- `kernel/vifast-plat-riscv64/src/user/preempt.rs` (+245), `user_run.rs` (+27), `user.rs` (2),
  `user/trap.rs` (5), `kernel/vifast-kbin-riscv64/src/proc_rt.rs` (+80/−34)
- `test/boot/dm17-preempt.sh` (mới), `test/boot/lib/term_resize.js` (bỏ giãn 120 ms; nghỉ đợt 12,5 s)

## Giới hạn / nợ

- `proc_rt.rs` **1474/1500** dòng (R1 còn 26 dòng dư — thêm code phải tách trước).
- Khe REG có thể còn entry cũ nếu TCB ObjId bị tái sử dụng trước lần `register` đầu tiên (chưa
  kích hoạt trong DM-17; ghi nợ).
- `parked` một slot/TCB: stop mới ghi đè stop cũ; trường hợp bị ghi đè chỉ là Yield/Preempt khi TCB
  đã Ready/Running (đã cân nhắc, không mất bookkeeping Blocked/Exit).
- Suite hồi quy chạy trên ảnh build từ worktree dirty=5 nhưng kernel chính xác là `415a32ed`; riêng
  z1–z3 là cây sạch `0c5f00ae`.
- Không chạy `gate --fast`/`nightly`/full `check` trong nhánh (lead chạy sau merge).
