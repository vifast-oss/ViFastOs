# KT-845 — Heartbeat & tự nhả writer lease khi mất mạng/ngắt đột ngột (DM-05, 0-spec, 0-kernel) — 2026-12-18

Trạng thái: **REVIEW** — merge `02b7039c` (nhánh `task/kt-845`: `2790f80e` code + `869d0b4c` đỏ-trước); T2 cuối đợt đang chờ.
Task: `KT-845` (`U5-2`, base `d1ff0b0b`); ngoài phạm vi `kernel/`/`spec/`; không sửa `agent/`.

## Tệp
- `tools/vifast-uigw/src/desktop_relay_cli.rs` (+312/−8): `RelayState` thêm `last_seen` từng WS + `lease_owner` (khớp `RequestWrite`↔`Ack`/`Rejected` theo FIFO) + watchdog 200 ms: WS giữ lease im lặng ≥ 15 s ⇒ gửi envelope `ReleaseWrite` thay client; WS đóng/kill đột ngột ⇒ gửi `ReleaseWrite` ngay; `Local` preempt / `Lease None` xoá owner. Guest vẫn là authority (policy/audit/lease do guest xử lý).
- `test/boot/desktop-lease-timeout.sh` (mới, 423 dòng, 5 TAP; env `KT845_TARGET` mặc định `target-task/kt845`, `KT845_SKIP_BUILD`, `KT845_IMAGE/UIGW_BIN/FSUTIL/LOGDIR`, `qemu_guard.sh`).
- `test/boot/lib/desktop_lease.js` (mới, 423 dòng; driver 2 WS + helper `SIGKILL`).
- `lib/vifast-gateway-core/tests/kt845_lease_timeout.rs` (mới, 238 dòng, 4 test host: TTL độc lập từng client + B heartbeat, disconnect ngay, Local preempt, heartbeat owner gia hạn đúng TTL).

## Đỏ-trước
- `bash test/boot/desktop-lease-timeout.sh` (`KT845_SKIP_BUILD=1`, ảnh build từ `d1ff0b0b`, `image_sha256_16=0a2f69c6a787bfdd`, uigw từ `d1ff0b0b`; log `/tmp/kt845-red1-tap.out`) — **2/5 đỏ**:
  ```
  ok 1 - boot-desktop-ready
  ok 2 - b-heartbeat-acked-khong-cat-som
  # check 3: không nhận Event::Lease { holder: null } trong 18 s (TTL 15 s; B heartbeat không được kéo dài A)
  not ok 3 - a-silent-ttl-15-18s-b-nhan-lease
  # check 4: không nhận Lease None trong 5 s sau khi kill WS giữ lease
  not ok 4 - kill-ws-owner-nha-lease-ngay
  ok 5 - heap-64k-no-panic-marker
  1..5
  # desktop-lease-timeout.sh: 2/5 ca đỏ
  ```
- Host test `kt845_lease_timeout.rs` **đã xanh trên mã nền `d1ff0b0b`** — gateway-core vốn đúng ở 4 ca này; ghi rõ để không nhận nhầm là đỏ-trước host.

## Xanh
- `bash test/boot/desktop-lease-timeout.sh` (build lại từ HEAD `2790f80e` sạch; log `/tmp/kt845-green-final-tap.out`) — **5/5 xanh**: `image_sha256_16=0a2f69c6a787bfdd` (ảnh guest không đổi byte — fix chỉ ở relay host); `Lease None` sau **15406 ms** (TTL 15 s, cửa sổ 14.5–18 s; B `RequestWrite` → Ack + Lease seq=5 holder=Agent); SIGKILL helper WS giữ lease → `Lease None` sau **18 ms**; stats cuối `audit=4 seq=9 heap=49910/65536 (<60000)`; `qemu_alive=1`, không PANIC.
- Hồi quy `test/boot/desktop-sync.sh` với relay đã sửa: **16/16 xanh** (log `/tmp/kt845-sync-regress-tap.out`).
- Host: `cargo test -p vifast-gateway-core`: **51 passed, 0 failed** (gồm 4 test mới); `cargo test -p vifast-uigw`: pass (module `desktop_relay_cli::tests` 6 pass, 5 test mới); lead kiểm lại `cargo test -p vifast-uigw` lúc 10:20 UTC: `13 passed`, `10 passed`, `2 passed` (0 failed).
- `cargo fmt --check -p vifast-uigw -p vifast-gateway-core`: PASS; `cargo clippy -p vifast-uigw --all-targets -- -D warnings`: PASS.

## Kiểm chứng 3 nghi vấn
1. **Không phải lỗi**: `termsrv_qemu::poll_gateway` gọi `self.gw.tick(tick)` với `gw: GuestDesktop`; `GuestDesktop::tick` (`user/uigw/src/lib.rs:879-882`) gọi `capture_deliveries(ds)` → đẩy khung ra `out` → `flush_gateway_out`; harness check 3 chứng minh WS nhận `Lease None`. Không sửa gì ở đây; heap cuối 49910/65536, không PANIC.
2. **Busy-poll (NỢ CÒN LẠI)**: `termsrv_qemu.rs:1799` `SYS_RECV` không timeout, nhưng desktop không treo vì shell (`shell_desktop`) vòng `END` gọi `yield_cpu(); term::get` (`user/programs/shell.rs:2204-2209`) đánh thức termsrv liên tục. **Đo (instrument tạm `poll_gateway`, đã revert, cây sạch)**: idle không WS, `polls=2686@tick=100`, `3038@110`, `3390@120`, `3744@130`, `4088@140` ⇒ **~344–356 lần poll_gateway/giây (~350/s) khi im lặng**; QEMU idle ~100% CPU (5 mẫu 87.9–100.0%) do vòng chính kernel không `wfi` (`proc_rt.rs:878`) — có sẵn từ trước, không riêng termsrv. ABI không có timeout cho `Recv`/`Wait` (futex không timeout — D2-53 Q4; `Tcb.SetTimeoutEp` chỉ khai trong `spec/abi.toml` chứ kernel không cài; `IrqControl` user ⇒ `NotSupported`). Muốn đánh thức định kỳ không poll cần đổi kernel/ABI — **ngoài phạm vi KT-845**, cần ticket riêng; **chưa xử lý, không che**.
3. **Đúng**: guest chỉ có một client mạng `remote_client = Actor::Agent(1)` (`user/uigw/src/lib.rs:590`); relay replay `Hello{client:2, Actor::Agent(1)}` và mọi WS đổ chung serial ⇒ B heartbeat/envelope gia hạn `last_heartbeat` của A (lease A không bao giờ hết), đóng WS A không được guest biết. Fix tối thiểu ở relay: watchdog 200 ms theo từng WS + `ReleaseWrite` khi im ≥15 s hoặc đóng/kill; không đổi giao thức relay↔guest/spec/kernel.

## Giới hạn còn lại
- Guest vẫn thấy 1 ClientId: `last_heartbeat` nội bộ bị traffic WS khác làm mới (relay bù bằng watchdog); va chạm `action_id` giữa các WS có thể làm lệch ghép pending (hiếm; `KT-846a`/`KT-846b` tách ClientId thật sẽ thay thế); đóng WS không phải owner không gửi disconnect; event vẫn broadcast chung. Đề nghị `KT-846a` coi relay watchdog này là lưới an toàn tạm.
- Busy-poll/ABI wake: nợ như trên (cần demand ticket riêng nếu muốn xử lý).
- Chưa nối harness vào `bin/lib`; chưa chạy T2/nightly — lead chạy cuối đợt.
