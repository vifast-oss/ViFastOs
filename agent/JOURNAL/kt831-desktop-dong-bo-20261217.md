# KT-831 — đóng U3-4: đồng bộ 2 chiều Native ↔ Web/Agent, heap 64 KiB, T2/nightly/soak

- Ngày: 2026-12-17/18 (UTC) · người làm: Lead (Agent 1) · worktree `main`, nhánh `main`.
- Commit mã: **`ab224842`** (`[KT-831] desktop dong bo 2 chieu: go lease bypass Local, terminal delta sink 64K, desktop-sync 15 checks + gate 106`), push `origin/main`; commit bằng chứng T2 `cabcf540`, nightly `a2e49324` (cùng inputs `fba7ad11d9b78abf`); commit harness `pmemsave` riêng: **`8aa24a4a`** (`[KT-834]`). Commit chốt sổ KT-831 (tệp này + STATE/NOW/K6/docs) sau soak.
- Kế hoạch: [`ke-hoach-kt831-tiep-theo-20261217.md`](ke-hoach-kt831-tiep-theo-20261217.md) — A2 (lease bypass + `tree_mut`), A3 (terminal sink/64 KiB/marker), A4 (`desktop-sync.sh`), KT-834 (`pmemsave-ring`).
- Bằng chứng thô (đã commit): [`kt831-evidence-20261217/`](kt831-evidence-20261217/).
- Ghi chú: **không sửa `spec/`**; **không nới ngưỡng** (check 15 vẫn `cap=65536`, `used<60000`); `queue`/`decisions` thuộc Agent 0, chưa cập nhật `KT-831`/`KT-834`/`KT-835` trong `QUEUE.md`.

## 0. Tóm tắt DoD

- **A2**: gỡ miễn trừ writer-lease cho `Actor::Local`; bỏ `Gateway::tree_mut()`; `Local` phải `RequestWrite`; `Confirm` chỉ `Local`; ghi audit `LeaseGranted` cho cấp lease; test đỏ-trước `local_without_lease_cannot_write` thất bại trên mã cũ (`c279b3c0`) đúng thông điệp, xanh trên mã mới.
- **A3**: `GuestDesktop` dùng `EventLog` compact (`LogEntry::Node(NodeId)` + cap **8**), đẩy terminal qua delta `Event::Upsert` (gộp theo prompt `shell>\n`), fast path terminal mã hoá thẳng từ cây vào 2 bộ đệm tái dùng (không clone `Node`/`Delivery`/`Vec`/event), bỏ delivery `Local`, bỏ Snapshot thừa lúc boot; marker `[UIGW]` + `stats` chỉ khi có hoạt động; marker/khung hoãn khi dòng serial text đang mở; tick TTL 10 Hz; audit/pending/lease/native-selection markers.
- **A4**: `test/boot/desktop-sync.sh` 15 checks (QEMU `product-desktop` + relay `vifast-uigw hub --desktop-relay` + WS Node thật) **15/15 xanh**, kể cả check 15 heap: `ready 15040/65536` → cuối `heap=46718/65536` (20 lệnh `echo`, heap đứng yên `46718` từ seq 15..31). Vế đỏ cùng harness trên baseline `780530d5`: **13/15 đỏ** (thiếu `ready`/`lease holder=agent`, guest OOM `alloc fail size=200 used=61448`, exit 95).
- **KT-834**: `pmemsave-ring` dùng gdbstub breakpoint (thay chờ marker serial), 9/9 red-selftest, 20/20 standalone; commit riêng `8aa24a4a`.
- **Cổng**: `check` **PASS** (`TỔNG check 204833 ms`); T2 `gate --fast` **PASS 106/106** (`@ab224842`, 1056609 ms, `build-inputs=fba7ad11d9b78abf`, `dirty=0`); `nightly --core` **PASS 3/3** (`nightly-20261217-145250-cabcf540`, `@cabcf540`, `dirty=0`, L1 567 s + Miri 775 s + đột biến 2832 s); `nightly --soak` **PASS 7/7** (`nightly-20261217-160247-a2e49324`, `@a2e49324`, `dirty=0`, 171/355/505/500 s + 8/6/8 s); cả ba dùng cùng inputs `fba7ad11d9b78abf`.

## 1. A2 — lease/confirm đúng quyền, bỏ `tree_mut()`

- `lib/vifast-gateway-core/src/gateway.rs`: xoá nhánh miễn trừ lease cho `Actor::Local`; `RequestWrite` vẫn cho `Local` **giành** lease (preempt) nhưng ghi `AuditOutcome::LeaseGranted`; `Confirm` chỉ chấp nhận `Local`; `Confirm` không còn tự `push_snapshot_to_remote()`.
- `lib/vifast-gateway-core/src/store.rs`: thêm `set_text_node`/`set_text_plain` (tái dùng `String`, tăng `version`); bỏ lối ghi trực tiếp kiểu `tree_mut()`.
- Test mới `lib/vifast-gateway-core/tests/g4_lease_confirm.rs` (5 ca, xanh trên `ab224842`):
  - `local_and_remote_without_lease_cannot_mutate_directly`
  - `agent_cannot_self_approve_confirm`
  - `agent_propose_local_approve_audits_chain`
  - `apply_backend_text_increments_seq_and_delivers_upsert`
  - `attach_last_seq_replays_backend_text_delta`
- **Đỏ trước** (worktree tạm `c279b3c0`, probe `lib/vifast-gateway-core/tests/kt831_red_probe.rs`): log [`a2-red-before.log`](kt831-evidence-20261217/a2-red-before.log) — `test local_without_lease_cannot_write ... FAILED` / `Actor::Local thiếu lease vẫn ghi được (lọt lease bypass)` / `test result: FAILED. 0 passed; 1 failed`. Worktree đỏ đã xoá sau khi chép log.

## 2. A3 — sink terminal + 64 KiB + marker

- `user/uigw/src/lib.rs`:
  - `sync_terminal_text` cắt đuôi `MAX_TEXT=256`, gộp theo prompt `shell>\n`; không còn `tree_mut()`.
  - `set_suppress_local_events(true)`: native `Local` đọc thẳng cây, gateway không clone event cho `Local` (trừ `ConfirmRequest` để mở hộp xác nhận).
  - `set_event_log_cap(8)` + cấp sẵn `VecDeque`; `LogEntry::Node(NodeId)` cho mọi `Upsert` (replay từ cây); `LogEntry::Event` chỉ cho Lease/Remove/Reject nhỏ.
  - Fast path `apply_backend_text_single_target` (gateway-core) + `encode_upsert_into` (ui-proto): terminal event không tạo `Delivery`/clone `Node`; payload + khung COBS ghi vào `payload_buf`/`out` tái dùng (`flush_out` giữ capacity). `out` gộp một bộ đệm thay `Vec<Vec<u8>>`.
  - Local attach bằng empty-delta `Some(seq)` (không tạo Snapshot), bỏ `push_snapshot_to_remote()` thừa lúc boot; remote `Attach(None)` vẫn phát Snapshot + Lease + Ack.
  - *Lệch khuyến nghị kế hoạch §4.3 (GIỮ `push_snapshot_to_remote()` lúc `new`)*: bỏ hẳn bản trùng vì `Attach(None)` của remote đã phát Snapshot ngay trong `new`; `desktop-sync.sh` check 2 xác nhận relay cache `Snapshot seq=1` đủ 6 nút. Không còn Snapshot thứ hai lúc boot, giảm heap đỉnh.
  - `select_file_node` idempotent: đã chọn đúng nút ⇒ chỉ `ensure_local_lease()` (preempt) — Tab ngang Files không phát action/Upsert/audit thừa; vẫn thỏa check 12.
- `user/programs/termsrv_qemu.rs`:
  - Tick 10 Hz (`SYS_CLOCK_READ`), `poll_gateway` ở hai điểm; marker `ready`, `audit`, `confirm=pending|approved|rejected`, `lease`, `native sel`, `stats` (chỉ khi có hoạt động), `flush_gateway_out` hoãn toàn bộ khung/marker khi `serial_line_open`; terminal sync chỉ khi cuối text là `shell>\n`.
  - `Line` 160→224 B cho marker; local confirm/reject in audit tổng hợp (`actor=local op=confirm decision=approved|rejected ticket=<t>`) để check 11 bắt được chuỗi.
  - Sau native confirm approve/reject gọi `sync_selection_from_gateway()` để clamp selection khi nút Files bị xoá (sửa check 12 tab về Files).
- `lib/vifast-ui-proto`: `Writer::with_capacity`/`from_vec`, `frame::encode_into`, `encode_upsert_into`, `node_wire_hint`/`event_wire_hint`; test mới `frame_encode_into_appends_byte_identical_to_encode` (xanh).
- Marker/quy ước: `# [UIGW] ...`; focus là marker cũ của `term_line!`: `# term: desktop: focus panel=<...> index=0`.

## 3. A4 — `desktop-sync.sh` 15/15 + heap

- Harness: `test/boot/desktop-sync.sh` (TAP, tự build trừ `KT831_SKIP_BUILD=1`, 1 QEMU qua `qemu_guard.sh`, QEMU `-serial tcp:...,server=on,wait=on`, relay hub, WS Node) + `test/boot/lib/desktop_ws.js` (WS thật + HMP + serial). 15 checks: boot ready; snapshot/on-demand attach; Agent no-lease reject; RequestWrite/Lease Agent; Agent open notes + native sel; Confirm t1; Agent self-approve Forbidden; Esc reject; Confirm t2; native approve + Remove/Ack; audit chain 5 marker; Local preempt + WS NoWriteLease; native key→Web Upsert; reconnect delta (no Snapshot); 20 echo heap.
- **Vế đỏ** (baseline `780530d5`, cùng harness, log [`sync-red.out`](kt831-evidence-20261217/sync-red.out) / [`sync-red-serial.log`](kt831-evidence-20261217/sync-red-serial.log)): `13/15 ca đỏ`; `# term: desktop=1 ...` nhưng thiếu `# [UIGW] ready ...`; check 4 thiếu `lease holder=agent`; check 5 `# u1a: alloc fail size=200 align=1 used=61448/65536`, `# u-mode exit: code=95` ⇒ 6–15 đỏ dây chuyền.
- **Vế xanh** (`ab224842`, log [`sync-green.out`](kt831-evidence-20261217/sync-green.out) / [`sync-green-serial.log`](kt831-evidence-20261217/sync-green-serial.log) / [`sync-green-driver.out`](kt831-evidence-20261217/sync-green-driver.out)): 15/15; check 1 `ready heap=15040/65536`; check 13/14 Upsert seq; check 15 `stats audit=10 seq=31 heap=46718/65536 (S_last=31)`, không panic, QEMU còn sống. Heap 46.718 B < 60.000; các stats seq 15..31 đều 46.718 (flat sau khi fast path bật).
- `desktop.sh` trên cùng ảnh: 15/15 (log [`desktop-green.out`](kt831-evidence-20261217/desktop-green.out), serial [`desktop-green-serial.log`](kt831-evidence-20261217/desktop-green-serial.log)); heap cuối ~22.979.
- Lần chạy trước tối ưu fast path: 14/15, check 15 OOM ở `echo h01` (`alloc fail size=384 used=65536`, exit 95) — lưu ở `/tmp/kt831-sync-green2|green3` (không commit; dùng để đối chiếu chi phí 1,24 KB/echo).

## 4. Heap 64 KiB — các quyết định then chốt

- Terminal event: `apply_backend_text_single_target` không clone `Node`, không `Delivery`/`Vec`/`encode_event`; `encode_upsert_into` ghi tiếp vào `payload_buf`; `frame::encode_into` ghi tiếp vào `out`; `flush_out` clear giữ capacity ⇒ mỗi echo không cấp phát thêm.
- Bỏ clone event cho `Local` (`suppress_local_events`) + `LogEntry::Node(NodeId)` cho Upsert + cap 8 + prealloc.
- Bỏ Snapshot Local/dup boot; `select_file_node` idempotent + `ensure_local_lease` trực tiếp.
- **Không nới ngưỡng**: check 15 giữ `cap==65536`, `used<60000`; final 46.718 B.

## 5. KT-834 — soak `pmemsave-ring`

- Commit `8aa24a4a`; thay đợi marker serial + `stop` (race dưới `-icount`) bằng gdbstub breakpoint tại `ktest_bridge11link_report` (sau `ok 42`) và `ktest_mem9mem_phase` (sau `ok 59`), `pmemsave` khi VM dừng, kiểm cửa sổ serial tại điểm dừng. Không đổi bộ kiểm (`counts[1:] == 0`, `HEADS[0]` tăng).
- Bằng chứng subagent: standalone 20/20, 5/5 dưới tải nhẹ, red-selftest 9/9; Lead chạy lại `--red-selftest` **9/9** trên cây chính; báo cáo [`kt834-pmemsave-chuan-doan-20261217.md`](kt834-pmemsave-chuan-doan-20261217.md).
- `KT-834` chưa có dòng QUEUE (Agent 0 thêm); `KT-835` (Files thật trên `fssrv`) vẫn là task đề xuất.

## 6. Cổng

- `./bin/vifast check`: **PASS** (exit 0; `TỔNG check 204833 ms`), gồm `test tests::terminal_sync_updates_seq_and_delivers_delta ... ok` (bước `workspace user`), clippy 3 arch user/root, R1..R5, doc/ABI.
- `T2 gate --fast` @ab224842 (log [`t2-gate-excerpt.log`](kt831-evidence-20261217/t2-gate-excerpt.log)): **PASS 106/106** (`registered=106 ran=106 skipped=0 failed=0`; `TỔNG gate --fast (T2) 1056609 ms`; `measure-key: commit=ab224842… build-inputs=fba7ad11d9b78abf kernel-inputs=31711eee20cd49ed dirty=0 untracked=0`); bước mới `QEMU desktop sync (KT-831)` **OK 85058 ms**, `QEMU desktop termsrv (KT-829)` **OK 40372 ms**; log serial/driver trong bước: [`t2-sync-serial.log`](kt831-evidence-20261217/t2-sync-serial.log), [`t2-sync-driver.out`](kt831-evidence-20261217/t2-sync-driver.out).
- `nightly --core` (`nightly-20261217-145250-cabcf540`, `HEAD=cabcf540 dirty=0`): **PASS 3/3** — L1-full **567 s**, Miri **775 s**, đột biến **2832 s**; summary [`nightly-20261217-145250-cabcf540/summary.log`](nightly/nightly-20261217-145250-cabcf540/summary.log); `# build: algo=kt134-v6 inputs=fba7ad11d9b78abf dirty=0` (cùng inputs với T2).
- `nightly --soak` (`nightly-20261217-160247-a2e49324`, `HEAD=a2e49324 dirty=0`): **PASS 7/7** — riscv64 171 s, aarch64 355 s, x86_64 505 s, x86_64-max 500 s, ảnh sản phẩm aarch64 8 s, x86_64 6 s, `pmemsave-ring` 8 s (bước 7 **PASS** sau KT-834); summary [`nightly-20261217-160247-a2e49324/summary.log`](nightly/nightly-20261217-160247-a2e49324/summary.log); `# build: algo=kt134-v6 inputs=fba7ad11d9b78abf dirty=0`.
- `pmemsave-ring.sh` standalone trên `ab224842` (trước nightly): **PASS** — `dump-a head=0`, `dump-b head=18`, `liveness: head 0 → 18`, 18 bản ghi 32 B giải mã, log [`pmemsave-main-standalone.log`](kt831-evidence-20261217/pmemsave-main-standalone.log).
- `T0`: ghi chú riêng — `./bin/vifast t0` auto-suy crate `vifast-programs` (vì touched `termsrv_qemu.rs`) và đỏ ở clippy/test host của các bin no_std (`duplicate lang item panic_impl`, lỗi có sẵn của T0, **không phải cổng**); các crate UI/gateway/uigw-guest liên quan xanh. `check` (cổng thật) xanh.

## 7. Giới hạn / còn lại

- Panel Files của `product-desktop` vẫn là **fixture node** (`hello.txt`/`notes.txt`), chưa nối `fssrv` — `KT-835`.
- Check 5 kiểm native **mirror selection** (`native sel=<i>`), không kiểm pixel đa panel; renderer native đa panel chưa được khẳng định.
- Marker `native sel` có lúc dính cuối dòng shell (vì `sync_selection_from_gateway` in trực tiếp, không qua `serial_line_open`). Dòng bắt đầu `#` nên relay `--serial-log` vẫn giữ và harness (regex không neo) vẫn khớp; nên hoãn marker khi dòng đóng là việc dọn tiếp.
- **T0** (không phải cổng): `./bin/vifast t0` auto-suy `vifast-programs` và đỏ ở clippy/test host của các bin no_std (`duplicate lang item panic_impl`), lỗi có sẵn của T0; các crate `vifast-gateway-core`, `vifast-ui-proto`, `vifast-uigw`, `vifast-uigw-guest` đều xanh. `check` (cổng thật) xanh.
- **Tiếp theo**: thiết kế KT-742 (audit bền trên `fssrv`) đã có báo cáo chỉ-đọc; B1 codec có thể vào worktree sạch sau khi KT-831 đóng băng; B3 cần sửa kernel rig (`proc_termsrv` + `proc_boot`, cấp FS endpoint + Frame 4 KiB) và T2/nightly mới. Xem `agent/JOURNAL/kt742-thiet-ke-20261218.md` (nếu đã ghi).
- `KT-742` (audit bền `fssrv`) READY; `KT-732` BLOCKED; cập nhật QUEUE/K6/STATE cuối cùng bởi Lead/Agent 0.
